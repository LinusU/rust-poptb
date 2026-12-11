//! Renderer-independent world state.
//!
//! This is the single source of truth that simulation mutates and rendering
//! observes. It deliberately has no dependency on Bevy or on any graphics
//! concept: everything is integers in the original game's units, so that the
//! simulation can stay bit-for-bit deterministic for lockstep multiplayer.
//!
//! Units: the world is a torus [`WORLD_UNITS`] across in both directions,
//! divided into [`MAP_SIZE`] x [`MAP_SIZE`] cells of [`CELL_UNITS`] each.

pub mod building;
pub mod computer;
pub mod land;
pub mod person;
pub mod random;
pub mod route;
pub mod rules;
pub mod thing;
pub mod things;
pub mod trigger;
pub mod vehicle;
pub mod wood;

use pop_assets::level::{Level, Script, ThingKind};

pub use building::{BuildingShapes, Plan};
pub use computer::{Bucket, Computer};
pub use land::{Built, Entering, Land, Pass, Quarter, Shore, Slope};
pub use person::{Gait, Guarding, Order, Person, Preaching, State, Wings};
pub use random::Random;
pub use route::{DeadEnd, Route, Routes};
pub use rules::Rules;
pub use thing::{
    Aim, Armageddon, Brings, Building, BuildingKind, Cast, Discovery, Drift, Effect, Fight, Figure,
    Flight, GROUP_SIZE, Group, GuardPost, Head, MOST_WORKERS, Mark, Melee, Motion, PersonKind,
    Piece, Riding, Rock, RockState, Ruin, SceneryKind, Shape, Shot, Soul, Stone, Thing, ThingClass,
    ThingId, Tribe, Vault, VehicleKind,
};
pub use things::{Pools, Things};
pub use trigger::Trigger;
pub use vehicle::Vehicle;
pub use wood::{Aloft, Burning, Flame, Stump, Timber, Want, WoodFinder, WoodWanted};

/// Cells along one side of the world.
pub const MAP_SIZE: usize = 128;
/// World units per cell.
pub const CELL_UNITS: u32 = 512;
/// World units along one side of the world; positions wrap at this.
pub const WORLD_UNITS: u32 = 65536;
/// A full turn in the game's angle units.
pub const FULL_TURN: i32 = 2048;

/// How many sounds played the world keeps for the front end to take.
pub const HEARD_KEPT: usize = 256;

/// A sound the game plays (`0x48a050`): its own number for it (its row
/// at `0x5acf60`), where it is heard from (nowhere: as loud everywhere)
/// and the flags it is played with. Played at a thing, the thing is
/// marked as sounding until the sound ends (flag `0x10` of `0x10`, which
/// the mixer clears, at `0x48ada3`); a sound that goes on, played every
/// turn, is only played while its thing is not. One that stops is not
/// played: the sound of the thing goes quiet if it is that one
/// (`0x48a770`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    pub sound: u16,
    pub at: Option<WorldPos>,
    pub flags: u16,
    pub thing: Option<ThingId>,
    pub unless_sounding: bool,
    pub stops: bool,
    /// Spoken for a tribe: `sound` is for the player's own tribe, this
    /// other one, if any, for another's (`0x89c6f0`, the tribe the player
    /// plays).
    pub voice: Option<(Tribe, Option<u16>)>,
}

/// A position on the torus, in world units. Arithmetic wraps for free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct WorldPos {
    pub x: u16,
    pub z: u16,
}

impl WorldPos {
    pub const fn new(x: u16, z: u16) -> Self {
        Self { x, z }
    }

    /// Centre of a cell.
    pub fn cell_center(cx: usize, cz: usize) -> Self {
        Self {
            x: (cx as u32 * CELL_UNITS + CELL_UNITS / 2) as u16,
            z: (cz as u32 * CELL_UNITS + CELL_UNITS / 2) as u16,
        }
    }

    pub fn cell(self) -> (usize, usize) {
        (
            (self.x as u32 / CELL_UNITS) as usize,
            (self.z as u32 / CELL_UNITS) as usize,
        )
    }

    /// Shortest signed offset from `self` to `other` around the torus.
    pub fn delta_to(self, other: WorldPos) -> (i32, i32) {
        (
            other.x.wrapping_sub(self.x) as i16 as i32,
            other.z.wrapping_sub(self.z) as i16 as i32,
        )
    }

    pub fn offset(self, dx: i32, dz: i32) -> Self {
        Self {
            x: (self.x as i32).wrapping_add(dx) as u16,
            z: (self.z as i32).wrapping_add(dz) as u16,
        }
    }
}

/// Lighting parameters stored with a level.
#[derive(Debug, Clone, Copy)]
pub struct Sunlight {
    pub shade_start: u8,
    pub shade_range: u8,
    pub inclination: u8,
}

/// Static facts about the loaded level.
#[derive(Debug, Clone)]
pub struct LevelInfo {
    pub number: u16,
    pub name: String,
    /// Landscape style, 0..36.
    pub land_style: u8,
    pub object_bank: u8,
    pub num_players: u8,
    pub fog: bool,
    pub sunlight: Sunlight,
    /// Where each tribe starts.
    pub tribe_starts: [WorldPos; 4],
    /// The places the computer players' scripts name by number: a half
    /// cell, x in the low byte and z in the high.
    pub markers: Vec<u16>,
}

/// How many spells' casts a tribe counts, by model from 0.
pub const CASTS_COUNTED: usize = 0x16;

/// The first frames of a follower standing and of the shaman walking,
/// as the level puts them down.
const STANDING: u16 = 0x30;
/// How one put away by a trigger is shown.
const PUT_AWAY: u16 = 0x28;
const SHAMAN_WALKING: u16 = 0x268;

impl TribeState {
    /// Bit `0x10000` of `0x93d`, which the original reads for all of it:
    /// set by a script, or as its shaman's lives run out. Such a tribe's
    /// shaman makes no site, leaves no soul and does not come back, and
    /// its stones are not sunk.
    pub fn forsaken(&self) -> bool {
        self.no_site || self.no_return
    }
}

/// What a tribe has that is not a thing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TribeState {
    /// The land is being levelled for its reincarnation site.
    pub levelling: bool,
    /// Where its reincarnation site is: to begin with, where its shaman
    /// starts.
    pub site: WorldPos,
    /// The height its reincarnation site stands at: the ground's to begin
    /// with, then what the land there is levelled to.
    pub site_height: i16,
    /// Its shaman has made the site.
    pub site_made: bool,
    /// Its shaman is not to make a site of her own (bit `0x10000` of
    /// `0x93d`): a computer player's script says so.
    pub no_site: bool,
    /// A level's script has said the player has lost, or won (bits
    /// `0x20000` and `0x40000` of `0x93d`, `0x49a1f0` and `0x49a1c0`).
    pub told_lost: bool,
    pub told_won: bool,
    /// Its computer player has staked everything on one attack (bit
    /// `0x40` of `0x941`, set by its script): it thinks no more and
    /// grows no more.
    pub last_stand: bool,
    /// Someone has changed state since the last stand sent its people
    /// (bit `0x400` of `0x941`), and whether the player had a shaman to
    /// be gone after then (bit `0x80`).
    pub stand_again: bool,
    pub stand_after_shaman: bool,
    /// Which way the ring of followers about the shaman has turned to
    /// (`0x919`), and the bits of her `0xb2` about it: 1, she is in an
    /// enemy's building; 2, there is no room to ring her where she
    /// stands; 4, she has walked since that was last looked at.
    pub escort_ring: u16,
    pub escort_marks: u8,
    /// How high the land lies round where the site is being made: what
    /// the shaman made of it before levelling.
    pub lie_of_land: i16,
    /// The stones standing round the site.
    pub stones: [Option<ThingId>; SITE_STONES],
    /// How many buildings its player has laid out one after another for
    /// the same people to build.
    pub laid_out: u8,
    /// The place its player is looking at. Builders with nothing to do
    /// turn to face the player.
    pub view: WorldPos,
    /// The way its player is looking.
    pub view_angle: i32,
    /// How many of its people there are of each kind, by [`PersonKind`]
    /// (from `0xa29` of its record, by model). Counted anew every turn,
    /// and as people are made.
    pub people: [i16; 8],
    /// How many of its buildings stand finished, by
    /// [`BuildingKind::number`] (from `0xb7d`).
    pub finished: [i16; 20],
    /// How many of its buildings there are, finished or not, by the same
    /// number (from `0xbaf`), but for vaults of knowledge and prisons.
    pub standing: [i16; 20],
    /// The room it has for people besides what its huts make (`0x921`):
    /// six for every tribe.
    pub room: i32,
    /// It takes part in the game (`0xc20`): it had people when the level
    /// began.
    pub in_play: bool,
    /// It is out of the game, beaten (`0x949`): 1 when it was, then 16
    /// more every 16 turns, up to `0x6f`.
    pub out: i32,
    /// Who plays it (`0xc1f`): 0 nobody, 1 the computer, 2 a human.
    pub player: u8,
    /// How often its shaman may yet die (`0xc5b`), where that was
    /// limited before a game of several players; 0 for no limit.
    pub lives: u8,
    /// Its shaman comes back no more (`0x10000` of `0x93d`).
    pub no_return: bool,
    /// Its shaman (`0x89da65`): the one the level puts down, not any
    /// made later.
    pub shaman: Option<ThingId>,
    /// How many follow its shaman (`0x917`), counted up as one is told
    /// to (and as a preacher is told to preach from a building), and
    /// counted anew once it changed.
    pub followers: i16,
    /// Who follows its shaman changed this turn (`0x91b`).
    pub followers_changed: bool,
    /// In a game of several players, it has won, and its people
    /// celebrate (bit 1 of `0x941`).
    pub won: bool,
    /// Mana come in that is yet to be shared out among its spells
    /// (`0x955`).
    pub mana_in: i32,
    /// A computer player's mana, which is not shared out (`0x94d`).
    pub mana_pool: i32,
    /// Mana owed it, which comes in a little at a time (`0x951`): so much
    /// a turn (`0xa07`), once there are no turns left to wait (`0xa05`).
    pub mana_owed: i32,
    pub owed_a_turn: i16,
    pub owed_wait: i16,
    /// The mana its people brought when it was last counted (`0x95d`).
    pub mana_brought: i32,
    /// What the advisor makes of how its spells are coming on (`0x961`):
    /// the mana the dearest spell still charging costs, times the spells
    /// charging, over how long that spell takes to charge, with what its
    /// trainers are given besides. Its people bringing much less than
    /// this, the player is told to charge fewer spells.
    pub advice: i32,
    /// Its mana: what the spells it has have stored between them
    /// (`0x959`).
    pub mana: i32,
    /// What each spell has stored towards its next charge, by model
    /// (`0x969` and on).
    pub spell_mana: [i32; rules::SPELLS],
    /// How many times its shaman has cast each spell, by model, for
    /// models below `0x16` (`0xc26` and on); a script may read it.
    pub casts: [u8; CASTS_COUNTED],
    /// The spells it has, by model, a bit each (not in its record but at
    /// `0x96070a`, `0x38` bytes a tribe, laid out as the start of the
    /// level header).
    pub spells: u32,
    /// Those of them that do not charge, a bit each by model less one
    /// (`0x10` there).
    pub not_charging: u32,
    /// The buildings it may build, a bit each by model (`0x04` there),
    /// and those it may build once (`0x0c`).
    pub buildings: u32,
    pub buildings_once: u32,
    /// The charges of each spell, by model, in the low four bits (`0x14`
    /// there).
    pub charges: [u8; 32],
    /// What the charges were before the opening phase, to be given back as
    /// it ends (`0xc3c`).
    pub kept_charges: [u8; 32],
    /// Turns until its shaman may cast again (`0xc5e`): set when she
    /// casts, if a person plays the tribe.
    pub cast_wait: u8,
    /// The cell its shaman last cast from (`0xa09`), in half cells: what
    /// the shot of the spell sets out above.
    pub cast_from: (u8, u8),
    /// How many ghosts it has (`0x9ed`), counted with the rest.
    pub ghosts: i32,
    /// How many of its people are in Armageddon's arena (in state 39;
    /// `0xa99`, of the counts by state from `0xa4b`), and whether it has
    /// sent them all there (bit `0x100` of `0x93d`).
    pub in_arena: i16,
    pub all_in_arena: bool,
    /// What its computer player keeps, if the computer plays it.
    pub computer: Computer,
}

/// The room every tribe has for people before it builds any huts.
pub const TRIBE_ROOM: i32 = 6;

/// How many stones stand round a reincarnation site.
pub const SITE_STONES: usize = 8;

/// What the guard towers with someone inside watch (`0x502090`): for
/// each cell, by bits of the tribes, which watch it (bits 4 to 7 of the
/// byte at `0x0b` of its record, at `0x8a03e4`), which with a spy inside
/// (bits 0 to 3 at `0x0f`) and which with a warrior inside (bits 4 to 7
/// at `0x0c`); and the alarm the player hears of someone who comes where
/// its towers watch (`0x8922dc`, its cell `0x89c6a1` and the turns it is
/// kept `0x89c6a5`).
#[derive(Debug, Clone)]
pub struct Watch {
    pub by: Vec<u8>,
    pub spies: Vec<u8>,
    pub warriors: Vec<u8>,
    pub intruder: Option<ThingId>,
    pub intruder_cell: Option<(usize, usize)>,
    pub intruder_kept: i32,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            by: vec![0; MAP_SIZE * MAP_SIZE],
            spies: vec![0; MAP_SIZE * MAP_SIZE],
            warriors: vec![0; MAP_SIZE * MAP_SIZE],
            intruder: None,
            intruder_cell: None,
            intruder_kept: 0,
        }
    }
}

impl Watch {
    /// The index of a cell's marks.
    pub fn at((x, z): (usize, usize)) -> usize {
        (z % MAP_SIZE) * MAP_SIZE + x % MAP_SIZE
    }
}

/// Something told to the player.
#[derive(Debug, Clone, Copy)]
pub struct Told {
    /// Its text, by number in the language file.
    pub text: u16,
    /// The turns it stays, 0 until the player is done with it.
    pub lasts: u16,
    /// It opens of itself.
    pub opens: bool,
    /// Which sort of message it is, 1 to 3: what shows it (`0x430bd0`).
    pub sort: u8,
    /// It is thrown away as its box is shut.
    pub goes_shut: bool,
}

/// What is counted of each tribe, by its place in [`World::tallies`].
pub mod tally {
    pub const FIGHTS_WON: usize = 0;
    pub const FIGHTS_LOST: usize = 1;
    /// Counted of the player at this machine only.
    pub const TRIBES_DESTROYED: usize = 2;
    pub const FOLLOWERS_KILLED: usize = 3;
    /// Buildings of others', counted of whoever damaged them last.
    pub const BUILDINGS_RAZED: usize = 4;
    pub const SHAMAN_KILLS: usize = 5;
    pub const FOLLOWERS_LOST: usize = 6;
    pub const BUILDINGS_LOST: usize = 7;
    pub const SHAMAN_DEATHS: usize = 8;
    pub const VAULTS_RAIDED: usize = 9;
    /// A bit for each spell, and for each building, that vaults gave.
    pub const VAULT_SPELLS: usize = 10;
    pub const VAULT_BUILDINGS: usize = 11;
    pub const COUNT: usize = 12;
}

/// What a level's script does with the player's camera and controls. A
/// place is a half cell, an angle of 2048 to the turn, and times are in
/// tenths of a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    /// The camera is put at a place, facing a way (`0x53`).
    Look { x: u8, z: u8, angle: i32 },
    /// The player is held off, or let go (`0x54`, `0x55`).
    Held(bool),
    /// A flight of the camera is begun to be put together (`0xb1`).
    New,
    /// It sets off (`0xb2`).
    Start,
    /// It stops (`0xb3`).
    Stop,
    /// Whether the player may go straight to its end (`0xb4`).
    Skippable(bool),
    /// It goes to a place (`0xb5`).
    Move { x: u8, z: u8, from: u16, over: u16 },
    /// It turns to face a way (`0xb6`).
    Turn { angle: i32, from: u16, over: u16 },
    /// It zooms, to so many hundredths either way (`0xb7`).
    Zoom { percent: i8, from: u16, over: u16 },
    /// A box of help about the stone head or the building at a place
    /// (`0xb9`).
    Help {
        x: u8,
        z: u8,
        head: bool,
        from: u16,
        over: u16,
    },
    /// Where it is to end (`0xba`).
    End {
        x: u8,
        z: u8,
        angle: i32,
        percent: i8,
    },
}

/// The whole mutable state of a game in progress.
#[derive(Debug, Clone)]
pub struct World {
    pub info: LevelInfo,
    pub land: Land,
    pub things: Things,
    /// The numbers the game is balanced by.
    pub rules: Rules,
    /// Where buildings stand, from the game's files.
    pub shapes: std::sync::Arc<BuildingShapes>,
    /// What is known of each tribe as a whole.
    pub tribes: [TribeState; 4],
    /// Each tribe's groups of people walking together, in the order they
    /// take their turns and are looked through by those who would join
    /// one: the oldest first, but those made this turn before them, the
    /// newest first.
    pub groups: [Vec<ThingId>; 4],
    /// The ways across the land that walkers have found.
    pub routes: Routes,
    /// Where the wood is, for those who fetch it.
    pub wood: WoodFinder,
    /// Simulation ticks elapsed.
    pub tick: u64,
    /// The simulation's random numbers.
    pub random: Random,
    /// The numbers the sounds draw from (`0x89bc72`), which a few things
    /// of the game draw from too. Sounds draw as the game is heard, a few
    /// dozen times a turn, so what the seed is is not the game's doing:
    /// as each thing takes its turn it is what `sound_seeds` gives for
    /// it, when something outside the game says, and otherwise it goes
    /// on from the last draw.
    pub sound: Random,
    pub sound_seeds: Vec<(ThingId, u32)>,
    /// The sounds the game has played (`0x48a050`), the latest last, for
    /// the front end to take; only the last [`HEARD_KEPT`] are kept.
    pub heard: Vec<Heard>,
    /// What the player is told (`0x499d90`), by the number of its text in
    /// the language file, the latest last, for the front end to take.
    pub told: Vec<Told>,
    /// The stone heads an angel has begun to break out of, for the front
    /// end to draw what is left of them (by their `0x78`, which a whole
    /// head has at 0 too).
    pub shattered: Vec<ThingId>,
    /// What a script does with the player's camera, each with the turn
    /// it was said on, for the front end to take.
    pub shows: Vec<(u64, Show)>,
    /// The player has been told the charge rate of the spells is too low
    /// (bit `0x800000` of `0x89b739`): it is told so once a game.
    pub advised: bool,
    /// What the manned guard towers watch, by cell.
    pub watch: Watch,
    /// The turn each tribe's player last told its people to walk, for the
    /// voice that says one of them found no way (`0x89bc22`, kept by the
    /// original for its own player alone, as the click is made).
    pub walked_at: [Option<u64>; 4],
    /// How many stones of a reincarnation site have begun to rise: every
    /// other one is heard (`0x98e7e4`).
    pub stones_risen: u32,
    /// How many wild men there were at the last count, and when the level
    /// began (`0x89bc76`, `0x96aa7e`).
    pub wild_men: i32,
    pub wild_men_at_start: i32,
    /// The wild man last counted, who is the first to go when a tribe
    /// grows (`0x890334`): the wild men are listed newest first, each to
    /// the head of the list.
    pub last_wild_man: Option<ThingId>,
    /// How many wild men there were in each square of 16 cells by 16 at
    /// the last count of every eighth turn (`0x8e03e4`), 8 squares along
    /// x to a row.
    pub wild_zones: [u8; 64],
    /// Armageddon, once it has begun (`0x96aa70`, with flag 2 of
    /// `0x89d17c`).
    pub armageddon: Option<ThingId>,
    /// Whom the path routines last worked for (`0x9557c8`). Whether a
    /// guard tower's cell has room is judged by this one.
    pub walker: Option<ThingId>,
    /// Fights are quick (flag `0x40` of `0x89d17c`, set by script command
    /// `0xb0` off and cleared by it on): one running at the other closes
    /// to fight hand to hand without first swinging at it, and nobody is
    /// struck reeling hand to hand.
    pub quick_fights: bool,
    /// For each tribe, a bit for each tribe it is allied with, its own
    /// among them (`0x9608b6`, from the level's header).
    pub allies: [u8; 4],
    /// The cells, as half cells, that drivers of vehicles have been sent
    /// to since the count before the things' turns (`0x969d92`, 16 at
    /// most), which others sent are not sent to.
    pub vehicles_sent_to: Vec<(u8, u8)>,
    /// The player has won, and its people celebrate (bit `0x2000000` of
    /// `0x89c661`).
    pub won: bool,
    /// A game of several human players (bit 8 of `0x89c661`): who is
    /// beaten and who has won goes otherwise.
    pub several_players: bool,
    /// The opening phase of such a game runs until this turn (bit `0x20`
    /// of `0x89d17c`, with `0x96aa92`).
    pub opening: Option<u32>,
    /// What each tribe has done in the level, for the screen at its end
    /// (`0x969dc6`; see [`tally`]).
    pub tallies: [[u32; tally::COUNT]; 4],
    /// Each hut the level comes with, and how many of its tribe's
    /// people of each kind the level's file lists before it: those the
    /// original has counted as it finishes the hut.
    pub huts_loaded: Vec<(ThingId, [u16; 8])>,
    /// Turns left of the count that has a tribe's fall heard (`0x89d166`).
    pub fall_heard: u8,
    /// How much the player's view is to shake this turn (`0x89ce82`, with
    /// flag `0x40` of `0x89c665`): an earthquake, a volcano, the arena of
    /// Armageddon or the island of Atlantis coming up sets it. Taken up
    /// by the drawing, and 0 again at the start of the next turn.
    pub shake: u8,
    /// What an Atlantis set sank, to be brought up again.
    pub sunken: Sunken,
    /// Each tribe's computer player's script, by tribe (none for the
    /// first, the human player's).
    pub scripts: [Option<Script>; 4],
}

/// The `General` models of a discovery (a spell or building to be found,
/// in a vault of knowledge or a stone head) and of the mark that shows one.
const DISCOVERY: u8 = 2;
pub const DISCOVERY_MARKER: u8 = 10;
/// How far above the ground a discovery hangs.
const DISCOVERY_HEIGHT: i16 = 800;

/// How far above the ground a level's bolt of Lightning is.
const BOLT_ABOVE: i16 = 0x400;

/// How many turns an earthquake lasts.
const QUAKE_TURNS: i16 = 0x78;

/// How many turns a level's blood lasts.
const BLOOD_LIFE: i16 = 12;

/// How many turns a volcano lasts.
const VOLCANO_TURNS: i16 = 0xa0;

/// The seed the original starts every level from.
const LEVEL_SEED: u32 = 0x09d7_8afe;

/// How far out a tribe that owns nothing in the level's file is from the
/// start (`0x949`): past where a beaten tribe's count stops going up.
const OUT_FROM_THE_START: i32 = 0x61;

impl World {
    /// Whether scenery fills a cell (flag 2 of the cell): a tree, a
    /// stone head or the like stands in it. What looks for scenery in
    /// cells often looks only in those. Kept here by what stands there.
    ///
    /// The original sets the flag again (`0x44fad0`) only as the level
    /// is set up, and as a tree or a fire is made or scenery goes. A
    /// stone of a site is made in play without that, so it fills no
    /// cell until something sets the flag again there.
    pub fn filled(&self, cx: i32, cz: i32) -> bool {
        self.things
            .in_cell(
                cx.rem_euclid(MAP_SIZE as i32) as usize,
                cz.rem_euclid(MAP_SIZE as i32) as usize,
            )
            .any(|id| {
                self.things.get(id).is_some_and(|thing| {
                    matches!(thing.class, ThingClass::Scenery(kind)
                        if self.rules.scenery_flags(kind) & thing::scenery::FILLS != 0)
                        && thing.stone.is_none_or(|stone| stone.fills)
                })
            })
    }

    /// Builds the starting state of a level.
    ///
    /// The original draws random numbers while it makes the things, and
    /// everything random later depends on how many. The same draws are made
    /// here, in the same order; most of their values are not used yet.
    pub fn from_level(level: &Level, shapes: &BuildingShapes, rules: Rules) -> Self {
        Self::from_level_for(level, shapes, rules, 1)
    }

    /// As [`World::from_level`], for as many human players: one, or
    /// several, who play the first tribes. With several (bit 8 of
    /// `0x89c661`) only their tribes are in the game, the level's
    /// creatures are not made, everyone it places but shamans is a wild
    /// man (`0x484a10`), and no tribe begins allied with another
    /// (`0x516eb0`, with nobody having made teams).
    pub fn from_level_for(
        level: &Level,
        shapes: &BuildingShapes,
        rules: Rules,
        humans: usize,
    ) -> Self {
        let several_players = humans > 1;
        // Where several play, the ghost army is a spell to be had
        // (`0x4c3200`), and so one the level's tribes keep.
        let mut rules = rules;
        if several_players {
            rules.spells[9].sort = 1;
        }
        // How many tribes are in the game: those the level is for, and
        // where several play, no more than they.
        let seats = (level.header.num_players as usize).min(if several_players {
            humans.min(4)
        } else {
            4
        });
        // The building, if any, that covers the cell of a place.
        fn covering<'a>(
            things: &'a Things,
            shapes: &BuildingShapes,
            at: WorldPos,
        ) -> Option<&'a Thing> {
            let (cx, cz) = at.cell();
            things.iter().find(|building| {
                let ThingClass::Building(kind) = building.class else {
                    return false;
                };
                !building.dormant
                    && building.building.is_some_and(|record| {
                        shapes
                            .covered_cells(
                                kind,
                                building.tribe.map_or(0, Tribe::index),
                                building.look,
                                building.angle,
                                record.corner,
                            )
                            .contains(&(cx as i32, cz as i32))
                    })
            })
        }
        let mut land = Land::as_loaded(level.heights.clone());
        let mut random = Random::new(LEVEL_SEED);
        let mut things = Things::new();
        let mut shamans = Vec::new();
        // The thing made from each file index.
        let mut loaded: Vec<(u16, ThingId)> = Vec::new();
        // How many of each tribe's people the file has had so far, by
        // kind, and what that was at each hut.
        let mut so_far = [[0u16; 8]; 4];
        let mut huts_loaded = Vec::new();
        for raw in &level.things {
            // What belongs to a tribe not in the game is not made
            // (`0x484a10`).
            if raw.owner >= 0 && raw.owner as usize >= seats {
                continue;
            }
            if several_players && raw.kind == ThingKind::Creature {
                continue;
            }
            let mut raw = raw.clone();
            if several_players && raw.kind == ThingKind::Person && raw.model != 7 {
                raw.model = 1;
                raw.owner = -1;
            }
            let raw = &raw;
            let mut look = 0;
            let mut add_on = None;
            let mut splits = 0;
            let mut facing = 0;
            let mut speed = 0;
            let mut idle = 0;
            let (mut until_tree, mut until_water) = (0, 0);
            let mut life = (0, 0);
            match (raw.kind, raw.model) {
                (ThingKind::Person, model) => {
                    // The way it will turn to face.
                    facing = (random.next() & (FULL_TURN as u32 - 1)) as i32;
                    match model {
                        1 => {
                            random.next(); // a speed, drawn again below
                            until_tree = person::wait(&mut random, person::TREE_WAIT);
                            until_water = person::wait(&mut random, person::WATER_WAIT);
                        }
                        _ => {}
                    }
                    if let Some(ThingClass::Person(kind)) = ThingClass::from_numbers(1, model) {
                        life = rules.roll_life(kind, &mut random);
                    }
                    // A follower has stood about for some time already.
                    idle = (random.next() & 0xff) as u16;
                    if model == 1 {
                        // The loader starts a wild man's state anew.
                        speed = rules.roll_speed(PersonKind::Wild, &mut random);
                    }
                }
                (ThingKind::Building, 1..=3) => {
                    look = (random.next() % building::HUT_LOOKS) as u8;
                    // Medium and large huts get an add-on six times in
                    // sixteen. It is one of three kinds, and all but the
                    // third can stand in two places.
                    if raw.model > 1 && random.next() & 0xf >= 10 {
                        let kind = (random.next() % 3) as u8;
                        let place = if kind == 2 { 2 } else { random.next() & 1 };
                        add_on = Some((kind, place as usize));
                    }
                }
                // An earthquake's setup draws which way it splits the
                // land.
                (ThingKind::Effect, 18 | 26) => {
                    splits = (random.next() & 3) as u8;
                }
                // The game makes the add-ons itself.
                (ThingKind::General, building::ADD_ON) => continue,
                _ => {}
            }
            let Some(read) = Thing::from_level(raw, ThingId(0)) else {
                continue;
            };
            // A person made on a building's cells rests in the middle of
            // the cell of its yard (`0x4d5920`, `0x4044b0`).
            let yard = match read.class {
                ThingClass::Person(_) => covering(&things, shapes, read.pos).and_then(|building| {
                    let ThingClass::Building(kind) = building.class else {
                        return None;
                    };
                    let record = building.building?;
                    let tribe = building.tribe.map_or(0, Tribe::index);
                    shapes
                        .front_and_yard(kind, tribe, building.look, record.corner, building.angle)
                        .map(|(_, yard)| yard)
                }),
                _ => None,
            };
            // A discovery set up in a vault of knowledge already standing
            // (`0x4fab89`) hangs at its second place (`0x404540`), as high
            // above the ground as that is; elsewhere 800 above it.
            let in_vault = match (raw.kind, raw.model) {
                (ThingKind::General, DISCOVERY) => {
                    covering(&things, shapes, read.pos).and_then(|vault| {
                        let ThingClass::Building(kind @ BuildingKind::VaultOfKnowledge) =
                            vault.class
                        else {
                            return None;
                        };
                        let tribe = vault.tribe.map_or(0, Tribe::index);
                        let corner = vault.building?.corner;
                        shapes.place_on(kind, tribe, vault.look, corner, vault.angle, 1)
                    })
                }
                _ => None,
            };
            let at = in_vault.map_or(read.pos, |(place, _)| place);
            let Some(thing) = things.make(read.class, read.tribe, at) else {
                continue;
            };
            if let Some(tribe) = read.tribe {
                match read.class {
                    ThingClass::Person(kind) => so_far[tribe.index()][kind as usize] += 1,
                    ThingClass::Building(kind) if kind.is_hut() => {
                        huts_loaded.push((thing.id, so_far[tribe.index()]));
                    }
                    _ => {}
                }
            }
            thing.angle = read.angle;
            thing.height = land.height_at(at);
            // An effect is set up no lower than the ground (`0x50bcd0`),
            // from 0; a bolt of Lightning `0x400` above it (`0x511ef0`).
            if raw.kind == ThingKind::Effect {
                thing.height = if raw.model == thing::effect::BOLT {
                    thing.height + BOLT_ABOVE
                } else {
                    thing.height.max(0)
                };
            }
            if (raw.kind, raw.model) == (ThingKind::Effect, thing::effect::QUAKE) {
                thing.effect = Some(Effect::Quake {
                    turns: QUAKE_TURNS,
                    way: splits,
                });
            }
            // Blood a level puts down is there so long, as any other is.
            if (raw.kind, raw.model) == (ThingKind::Effect, thing::effect::BLOOD) {
                thing.effect = Some(Effect::Passing { life: BLOOD_LIFE });
            }
            if (raw.kind, raw.model) == (ThingKind::Effect, thing::effect::VOLCANO) {
                thing.effect = Some(Effect::Volcano {
                    turns: VOLCANO_TURNS,
                });
            }
            if (raw.kind, raw.model) == (ThingKind::General, DISCOVERY) {
                thing.height += in_vault.map_or(DISCOVERY_HEIGHT, |(_, above)| above);
                thing.discovery = Some(Discovery {
                    what: raw.extra[0],
                    which: raw.extra[1] as u32,
                    how: raw.extra[2],
                    at_once: raw.extra[3] != 0,
                    mana: u32::from_le_bytes([
                        raw.extra[4],
                        raw.extra[5],
                        raw.extra[6],
                        raw.extra[7],
                    ]),
                    ..Discovery::default()
                });
            }
            let height = thing.height;
            thing.timber = rules.timber(thing.class);
            loaded.push((raw.index, thing.id));
            let ThingClass::Building(kind) = thing.class else {
                if let ThingClass::Person(kind) = thing.class {
                    // People start out facing along z and turn to a way
                    // of their own in their first turns.
                    thing.angle = 0;
                    thing.motion = Some(Motion {
                        aim: Aim::Facing(facing),
                        re_aim: true,
                        speed,
                        ..Motion::standing(0, thing.pos)
                    });
                    // A wild man starts out standing, a follower waiting
                    // for orders.
                    let wild = kind == PersonKind::Wild;
                    let middle = yard.unwrap_or(thing.pos);
                    let middle =
                        WorldPos::new(middle.x & 0xfe00 | 0x100, middle.z & 0xfe00 | 0x100);
                    let state = if wild {
                        State::ROAMING
                    } else {
                        State::UNDER_ORDERS
                    };
                    thing.person = Some(Person {
                        state,
                        came_from: if wild { state } else { State::NONE },
                        stage: wild as u8,
                        entered: true,
                        goal: middle,
                        rest: middle,
                        idle: if wild { 0 } else { idle },
                        until_tree,
                        until_water,
                        life: life.0,
                        most_life: life.1,
                        // A spy looks like one of its own.
                        disguise: match (kind, thing.tribe) {
                            (PersonKind::Spy, Some(tribe)) => (tribe.index() as u8) << 6,
                            _ => 0,
                        },
                        // A follower is shown standing (group 0 of
                        // `0x5a6d50`); the shaman as she sets off, below.
                        anim: if wild || kind == PersonKind::Shaman {
                            0
                        } else {
                            STANDING
                        },
                        // A wild man's last attacker (`0xb0`) is tribe 0.
                        killer: wild.then_some(Tribe::Blue),
                        ..Person::default()
                    });
                    if kind == PersonKind::Shaman {
                        shamans.push(thing.id);
                    }
                }
                // A discovery that is there from the start is marked.
                if (raw.kind, raw.model) == (ThingKind::General, DISCOVERY) && raw.extra[2] == 1 {
                    if let Some(mark) =
                        things.make(ThingClass::Marker(6, DISCOVERY_MARKER), None, at)
                    {
                        mark.height = height;
                        mark.mark = Some(Mark {
                            what: raw.extra[0],
                            which: raw.extra[1] as u32,
                            ..Mark::default()
                        });
                    }
                }
                continue;
            };
            let (at, angle) = (read.pos, read.angle);
            let tribe = read.tribe.map_or(0, Tribe::index);
            thing.look = look;
            // It stands finished, its ground yet to be set; a vault of
            // knowledge stands shut.
            thing.building = Some(Building {
                under_way: false,
                progress: 4,
                ground_unset: true,
                vault: (kind == BuildingKind::VaultOfKnowledge).then(|| Vault {
                    model: thing::vault::SHUT,
                    ..Vault::default()
                }),
                ..Building::begun(WorldPos::new(at.x & 0xfe00, at.z & 0xfe00), None)
            });
            let id = thing.id;
            if let Some(pos) = shapes.position(kind, tribe, look, at, angle) {
                things.move_to(id, pos);
                if let Some(thing) = things.get_mut(id) {
                    thing.height = land.height_at(pos);
                }
            }
            if let Some((add_on, place)) = add_on
                && let Some(pos) = shapes.add_on_position(kind, tribe, look, at, angle, place)
                && let Some(thing) =
                    things.make(ThingClass::Marker(6, building::ADD_ON), read.tribe, pos)
            {
                thing.angle = angle;
                thing.look = add_on;
                thing.height = land.height_at(pos);
                let add_on = thing.id;
                if let Some(record) = things.get_mut(id).and_then(|hut| hut.building.as_mut()) {
                    record.add_on = Some(add_on);
                }
            }
        }
        // The things are put on the land as the loader leaves it; then it
        // is folded as it stands.
        land.fold_again();
        // What a trigger is linked to stays out of the world until the
        // trigger goes off, and a person put away like that draws once.
        let mut dormant = std::collections::BTreeSet::new();
        for trigger in &level.things {
            if (trigger.kind, trigger.model) == (ThingKind::General, 6) {
                dormant.extend(
                    trigger.extra[6..26]
                        .chunks_exact(2)
                        .filter_map(|link| u16::from_le_bytes([link[0], link[1]]).checked_sub(1)),
                );
            }
        }
        // It enters state 0 (`0x4d2740`), drawing its speed, and stands
        // there doing nothing; its copy starts out so. They are put away
        // trigger by trigger, the last in the file first, each in the
        // order of its links.
        let mut put_away = std::collections::BTreeSet::new();
        let order: Vec<u16> = level
            .things
            .iter()
            .rev()
            .filter(|trigger| (trigger.kind, trigger.model) == (ThingKind::General, 6))
            .flat_map(|trigger| {
                trigger.extra[6..26]
                    .chunks_exact(2)
                    .filter_map(|link| u16::from_le_bytes([link[0], link[1]]).checked_sub(1))
                    .collect::<Vec<_>>()
            })
            .filter(|&index| put_away.insert(index))
            .collect();
        for raw in order
            .iter()
            .filter_map(|&index| level.things.iter().find(|raw| raw.index == index))
        {
            if raw.kind != ThingKind::Person {
                continue;
            }
            let id = loaded.iter().find(|&&(index, _)| index == raw.index).map(|&(_, id)| id);
            let Some(thing) = id.and_then(|id| things.get_mut(id)) else {
                random.next();
                continue;
            };
            let ThingClass::Person(kind) = thing.class else {
                random.next();
                continue;
            };
            let speed = rules.roll_speed(kind, &mut random);
            if let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) {
                person.state = State::NONE;
                person.idle = 0;
                person.anim = PUT_AWAY;
                motion.speed = speed;
            }
        }
        for &(index, id) in &loaded {
            things.set_dormant(id, dormant.contains(&index));
        }
        // A trigger keeps what its level record says of it, armed, its
        // head to be shown anew.
        for raw in &level.things {
            if (raw.kind, raw.model) != (ThingKind::General, 6) {
                continue;
            }
            let Some(&(_, id)) = loaded.iter().find(|&&(index, _)| index == raw.index) else {
                continue;
            };
            let e = &raw.extra;
            let mut links = [None; trigger::LINKS];
            for (link, bytes) in links.iter_mut().zip(e[6..26].as_chunks::<2>().0) {
                *link = u16::from_le_bytes(*bytes).checked_sub(1).and_then(|index| {
                    loaded
                        .iter()
                        .find(|&&(at, _)| at == index)
                        .map(|&(_, id)| id)
                });
            }
            if let Some(thing) = things.get_mut(id) {
                thing.trigger = Some(Trigger {
                    kind: e[0],
                    rings: e[1],
                    chance: e[2],
                    times: e[3],
                    most: i16::from_le_bytes([e[4], e[5]]),
                    flags: trigger::ARMED,
                    show_head: 2,
                    links,
                    rest: 1,
                    needed: i32::from_le_bytes([e[26], e[27], e[28], e[29]]),
                    more_needed: i16::from_le_bytes([e[30], e[31]]),
                    ..Trigger::default()
                });
            }
        }
        // A stone head in a trigger's cell is told what the trigger is
        // linked to (`0x4851e0`): the newest there, if any.
        for thing in things.iter_mut() {
            if thing.class == ThingClass::Scenery(SceneryKind::StoneHead) {
                // As all the scenery of a level begins.
                thing.head = Some(Head {
                    jolted: true,
                    ..Head::default()
                });
            }
        }
        for trigger in &level.things {
            if (trigger.kind, trigger.model) != (ThingKind::General, 6) {
                continue;
            }
            let found = |index: u16| {
                level.things.iter().find(|raw| {
                    raw.index == index && (raw.kind, raw.model) == (ThingKind::General, DISCOVERY)
                })
            };
            let found: Vec<u8> = trigger.extra[6..26]
                .as_chunks::<2>()
                .0
                .iter()
                .filter_map(|&link| u16::from_le_bytes(link).checked_sub(1))
                .filter_map(found)
                .map(|discovery| discovery.extra[2])
                .collect();
            if let Some(record) = loaded
                .iter()
                .find(|&&(index, _)| index == trigger.index)
                .and_then(|&(_, id)| things.get_mut(id))
                .and_then(|thing| thing.trigger.as_mut())
            {
                record.flags &= !(trigger::TO_DISCOVERY_3 | trigger::TO_DISCOVERY_1);
                if found.contains(&3) {
                    record.flags |= trigger::TO_DISCOVERY_3;
                }
                if found.contains(&1) {
                    record.flags |= trigger::TO_DISCOVERY_1;
                }
            }
            let kind = if trigger.extra[0] == trigger::SHAMAN_NEAR {
                1
            } else if trigger.extra[0] == trigger::SHAMAN_NEAR_TOO {
                5
            } else if found.contains(&3) {
                2
            } else if found.contains(&1) {
                3
            } else {
                4
            };
            let cell = WorldPos::new(trigger.pos_x, trigger.pos_z).cell();
            let newest = loaded.iter().rev().map(|&(_, id)| id).find(|&id| {
                things
                    .get(id)
                    .is_some_and(|thing| thing.head.is_some() && thing.pos.cell() == cell)
            });
            if let Some(head) = newest.and_then(|id| things.get_mut(id)) {
                let mut shown = Head {
                    jolted: true,
                    ..Head::default()
                };
                shown.show(kind, trigger::ARMED, false, true);
                head.head = Some(shown);
            }
        }
        // Nobody walks through the cell of a stone head or a portal.
        // (The original lets a portal whose byte `0x88` is 1 be walked
        // through, but nothing sets that byte.)
        for thing in things.iter().filter(|thing| !thing.dormant) {
            if let ThingClass::Scenery(SceneryKind::StoneHead | SceneryKind::Portal) = thing.class {
                let (cx, cz) = thing.pos.cell();
                land.set_blocked(cx as i32, cz as i32, true);
            }
        }
        // Each shaman is given an order once everything is made, to go
        // to where she stands and make ready her tribe's reincarnation
        // site, and draws the speed to go about it at: tribe by tribe.
        let mut tribes = [TribeState::default(); 4];
        let mut routes = Routes::new();
        shamans.sort_by_key(|&id| {
            things
                .get(id)
                .and_then(|thing| thing.tribe)
                .map_or(4, Tribe::index)
        });
        for shaman in shamans {
            let speed = rules.roll_speed(PersonKind::Shaman, &mut random);
            // One standing on a prison's cell is given no order: she is
            // held in it (`pop_sim::prison::hold_loaded`), which draws
            // the speed.
            let held = things.get(shaman).is_some_and(|thing| {
                covering(&things, shapes, thing.pos).is_some_and(|building| {
                    building.class == ThingClass::Building(BuildingKind::Prison)
                })
            });
            let Some(thing) = things.get_mut(shaman) else {
                continue;
            };
            if let Some(tribe) = thing.tribe {
                tribes[tribe.index()].site = thing.pos;
                tribes[tribe.index()].site_height = thing.height;
            }
            if held {
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = speed;
                }
                continue;
            }
            // Where she goes is the middle of her cell.
            let middle = WorldPos::new(thing.pos.x & 0xfe00 | 0x100, thing.pos.z & 0xfe00 | 0x100);
            if let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) {
                person.came_from = person.state;
                person.give(Order::MakeSite(middle));
                person.idle = 0;
                person.until_group = 8;
                // Shown walking (group 1 of `0x5a6d50`), the step fresh.
                person.anim = SHAMAN_WALKING;
                person.fresh = true;
                motion.speed = speed;
                motion.aim = Aim::Point(middle);
                motion.waypoint = middle;
                motion.slows_to_stop = true;
                motion.finds_way = true;
            }
            // She asks the way there, which takes a route and, as she
            // is there already, gives it up again.
            if let Some(slot) = routes.free_slot() {
                routes.join(slot);
                routes.leave(slot);
            }
        }
        // Every tribe has the same room to begin with; and how many wild
        // men there are when the level begins caps how many there can be
        // again.
        let mut wild_men_at_start = 0;
        for tribe in &mut tribes {
            tribe.room = TRIBE_ROOM;
        }
        for thing in things.iter().filter(|thing| !thing.dormant) {
            if thing.class == ThingClass::Person(PersonKind::Wild) {
                wild_men_at_start += 1;
            }
        }
        // Each tribe the level is for takes part in the game (`0x42b660`),
        // and one that owns nothing in the file is out from the start
        // (`0x484a10`; an effect of model `0x51` and a general thing of
        // model 6 are taken to be the first tribe's).
        let mut owns = [false; 4];
        for raw in &level.things {
            if !(0..seats as i8).contains(&raw.owner) {
                continue;
            }
            let owner = match (raw.kind, raw.model) {
                (ThingKind::Effect, 0x51) | (ThingKind::General, 6) => 0,
                _ => raw.owner as usize,
            };
            owns[owner] = true;
        }
        for (index, tribe) in tribes.iter_mut().enumerate().take(seats) {
            tribe.in_play = true;
            if !owns[index] {
                tribe.out = OUT_FROM_THE_START;
            }
        }
        // The first tribe is the human player's and has the spells the
        // level's header gives (`0x42ca00`); the computer players' have
        // theirs from their own records (`0x485e60`). None has a spell
        // that is none in the rules, and every one in the game starts
        // with the same mana (`0x42b75a`).
        for (index, tribe) in tribes.iter_mut().enumerate() {
            if index == 0 {
                tribe.spells = level.header.spells_available;
                tribe.not_charging = level.header.spells_not_charging;
                tribe.buildings = level.header.buildings_available;
                tribe.buildings_once = level.header.buildings_once;
            } else if let Some(computer) = level.computers.get(index - 1) {
                tribe.spells = computer.spells_available;
                tribe.not_charging = computer.spells_not_charging;
                tribe.buildings = computer.buildings_available;
                tribe.buildings_once = computer.buildings_once;
                tribe.charges = computer.spells_once;
            }
            for (model, spell) in rules.spells.iter().enumerate() {
                if spell.sort != 1 {
                    tribe.spells &= !(1 << model);
                }
            }
            if tribe.in_play {
                tribe.player = if index == 0 { 2 } else { 1 };
                tribe.mana_in = rules.start_mana;
                if index != 0 {
                    tribe.computer = Computer::new();
                }
            }
        }
        // Each tribe's record keeps the half cell its shaman was put in
        // (`0x485b9a`), set up after the computer players were.
        for thing in things.iter() {
            if let (ThingClass::Person(PersonKind::Shaman), Some(tribe)) =
                (thing.class, thing.tribe)
            {
                let (x, z) = ((thing.pos.x >> 8) & 0xfe, (thing.pos.z >> 8) & 0xfe);
                tribes[tribe.index()].computer.shaman_start = z << 8 | x;
                tribes[tribe.index()].shaman = Some(thing.id);
            }
        }
        let mut tribe_starts = [WorldPos::default(); 4];
        for (start, raw) in tribe_starts.iter_mut().zip(&level.tribes) {
            *start = WorldPos::new(raw.start_x as u16, raw.start_z as u16);
        }
        Self {
            info: LevelInfo {
                number: level.number,
                name: level.header.name.clone(),
                land_style: level.header.land_style,
                object_bank: level.header.object_bank,
                num_players: level.header.num_players,
                fog: level.header.uses_fog(),
                sunlight: Sunlight {
                    shade_start: level.sunlight.shade_start,
                    shade_range: level.sunlight.shade_range,
                    inclination: level.sunlight.inclination,
                },
                tribe_starts,
                markers: level.header.markers.clone(),
            },
            land,
            things,
            rules,
            shapes: std::sync::Arc::new(shapes.clone()),
            tribes,
            groups: Default::default(),
            routes,
            wood: WoodFinder::default(),
            tick: 0,
            random,
            sound: Random::new(0),
            sound_seeds: Vec::new(),
            heard: Vec::new(),
            told: Vec::new(),
            shattered: Vec::new(),
            shows: Vec::new(),
            advised: false,
            watch: Watch::default(),
            walked_at: [None; 4],
            stones_risen: 0,
            wild_men: wild_men_at_start,
            wild_men_at_start,
            last_wild_man: None,
            wild_zones: [0; 64],
            armageddon: None,
            walker: None,
            quick_fights: false,
            allies: if several_players {
                [1, 2, 4, 8]
            } else {
                level.header.default_allies
            },
            vehicles_sent_to: Vec::new(),
            won: false,
            huts_loaded,
            tallies: [[0; tally::COUNT]; 4],
            several_players,
            opening: None,
            fall_heard: 0,
            shake: 0,
            sunken: Sunken::default(),
            scripts: std::array::from_fn(|index| {
                let script = index
                    .checked_sub(1)
                    .and_then(|player| level.scripts.get(player));
                script.map(Computer::script)
            }),
        }
    }

    /// Whether a tribe takes another, or nobody's, as a friend
    /// (`0x4f6800`): its own tribe, one it is allied with, and nobody do.
    pub fn allied(&self, tribe: Tribe, other: Option<Tribe>) -> bool {
        match other {
            Some(other) if other != tribe => self.allies[tribe.index()] & 1 << other.index() != 0,
            _ => true,
        }
    }

    pub fn things(&self) -> impl Iterator<Item = &Thing> {
        self.things.iter()
    }

    pub fn thing(&self, id: ThingId) -> Option<&Thing> {
        self.things.get(id)
    }

    /// A sensible place to first point the camera: the blue shaman, else the
    /// first building, else the middle of the map.
    pub fn default_focus(&self) -> WorldPos {
        let shaman = self.things().find(|t| {
            t.tribe == Some(Tribe::Blue)
                && matches!(t.class, ThingClass::Person(PersonKind::Shaman))
        });
        let building = self
            .things()
            .find(|t| matches!(t.class, ThingClass::Building(_)));
        // In the opening phase there is no shaman yet, and the view is
        // on the site.
        self.opening
            .map(|_| self.tribes[Tribe::Blue.index()].site)
            .or_else(|| shaman.or(building).map(|t| t.pos))
            .unwrap_or(WorldPos::cell_center(MAP_SIZE / 2, MAP_SIZE / 2))
    }
}

/// How many cells a side the island an Atlantis set sinks is.
pub const SUNKEN_SIDE: usize = 25;
/// The most things of the island it keeps a record of.
pub const SUNKEN_THINGS: usize = 50;

/// The record an Atlantis set keeps of the island it sinks (`0x96a4bf`),
/// to bring it up again.
#[derive(Debug, Clone, Default)]
pub struct Sunken {
    /// The height of each point of the square, by rows along z: up to 254,
    /// 0 for none; and 255 for one of the shore about it, made so as the
    /// island comes up.
    pub heights: Vec<u8>,
    /// What stood there (`0x96a730`), as many as were found in the cells
    /// it looked in before it had 50.
    pub things: Vec<Sunk>,
}

/// A thing of the sunken island (6 bytes at `0x96a730`).
#[derive(Debug, Clone, Copy)]
pub struct Sunk {
    pub kind: u8,
    pub model: u8,
    /// Where, in half cells from the square's corner.
    pub dx: u8,
    pub dz: u8,
    /// How high it stood, up to 254.
    pub height: u8,
    /// Its angle over 16.
    pub angle: u8,
    /// It has been made again (the angle written over with 255).
    pub made: bool,
}
