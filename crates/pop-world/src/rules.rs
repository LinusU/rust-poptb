//! The numbers a game is balanced by.
//!
//! The original has them built in and lets its balance file change some;
//! [`Rules::default`] is what is built in.

use pop_assets::Constants;

use crate::{BuildingKind, PersonKind, Random, SceneryKind, ThingClass, Timber};

/// Where Armageddon's arena heights are in the executable, and the side
/// of the square of cells they are for.
const ARENA_HEIGHTS_AT: u32 = 0x59da28;
/// Where the numbers of the texts of the scripts' messages are, and how
/// many are read: more than any script names.
const MESSAGE_TEXTS_AT: u32 = 0x5ae310;
const MESSAGE_TEXTS: usize = 256;
/// Where the table of spell models is, and how long a row of it.
const SPELLS_AT: u32 = 0x5a80d0;
const SPELL_ROW: u32 = 0x3e;
/// Where the table of people models is (by model, the kind's number
/// plus one), and how long a row; at 2 of a row is its row of the table
/// of movement, and in that, at 6, how fast it runs at the least.
const PEOPLE_AT: u32 = 0x5a7064;
const PEOPLE_ROW: u32 = 50;
const MOVEMENT_AT: u32 = 0x5a7b90;
const MOVEMENT_ROW: u32 = 26;
const RUN_AT: u32 = 6;
/// Where the table of scenery models is, and how long a row; its flags
/// are the `u32` at 0 of a row.
const SCENERY_AT: u32 = 0x5a79c4;
/// The animation whose frames a fidget is counted by, whoever fidgets
/// (`0x4d7d7e`).
const FIDGET_ANIMATION_AT: u32 = 0x5a6adc;
/// The table of animations people play (`0x5a6af9`, 11 bytes a row), of
/// whose rows byte 2 is how many times more than once one is played.
const PLAYED_AT: u32 = 0x5a6af9;
const PLAYED_ROW: u32 = 11;
/// The rows of that table a brave, a warrior and a firewarrior fidget by
/// (`0x4d4040` with `0xa1`, `0xa2` and `0xa3`).
const FIDGET_ROWS: [(PersonKind, u32); 3] = [
    (PersonKind::Brave, 14),
    (PersonKind::Warrior, 15),
    (PersonKind::Firewarrior, 18),
];
const SCENERY_ROW: u32 = 0x18;
/// Where the table of building models is, how long a row, and where in a
/// row the wood a building brought up again is short of.
const BUILDINGS_AT: u32 = 0x5a7228;
const BUILDING_ROW: u32 = 0x4c;
/// Where in a building's row its help's texts are, and how many models of
/// building there are.
const HELP_AT: u32 = 4;
const BUILDING_MODELS: usize = 20;
const RAISED_SHORT_AT: u32 = 0x1c;
/// How many scenery models there are, with the 0 that is none.
pub const SCENERY_MODELS: usize = 26;
pub const ARENA_CELLS: usize = 24;

/// How many models the game numbers.
const MODELS: usize = 158;

/// What a model breaks into: its points, scale, and for each face its
/// second flags and the points at its corners.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shards {
    pub scale: u32,
    pub points: Vec<[i16; 3]>,
    pub faces: Vec<(u8, Vec<usize>)>,
    /// Where its faces begin among all the bank's faces.
    pub first_face: usize,
}

impl From<&pop_assets::object3d::Model> for Shards {
    fn from(model: &pop_assets::object3d::Model) -> Self {
        Shards {
            scale: model.scale,
            points: model.points.clone(),
            faces: model
                .faces
                .iter()
                .map(|face| {
                    let corners = face.corners.iter().map(|corner| corner.point as usize);
                    (face.flags2, corners.collect())
                })
                .collect(),
            first_face: model.first_face,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    /// How fast each kind of person walks over flat ground, in units a
    /// turn, by [`PersonKind`]. A stretch of walking is done at this or
    /// up to a quarter more.
    pub pace: [i32; 8],
    /// How fast each kind of person runs at the least (`0x5a7b96`, by the
    /// kind's row of movement).
    pub run: [i32; 8],
    /// How many turns each kind of person fidgets for when it does, by
    /// [`PersonKind`]; 0 for those that do not. It is the frames of one
    /// animation, the brave's fidget whoever fidgets, times how many
    /// times the kind plays it ([`Rules::take_animations`]); these are
    /// for the animations the game comes with.
    pub fidget: [i16; 8],
    /// The animation a fidget is counted by, and how many times each kind
    /// plays it (read from the executable).
    pub fidget_animation: usize,
    pub fidget_rounds: [i16; 8],
    /// How much wood each kind of person can carry, by [`PersonKind`],
    /// a hundred to the log.
    pub carries: [i16; 8],
    /// The life each kind of person is made with, by [`PersonKind`]
    /// (`0x0c` of the people table's row). See [`Rules::roll_life`].
    pub life: [i32; 8],
    /// How hard each kind of person hits in a fight at full life, by
    /// [`PersonKind`] (`0x17` of the people table's row).
    pub fight_damage: [i32; 8],
    /// How much life a sting of a swarm takes (`0x5aa514`).
    pub swarm_hurt: i32,
    /// How long the shape of a building that lost wood to burning sends
    /// nobody for wood (`SW_BLDG_DAMAGE_DELAY`, `0x5aa4fc`).
    pub smoulders_for: u16,
    /// How many turns Firestorm lasts (`0x5aa590`).
    pub firestorm_turns: i16,
    /// About how many turns one drawn to listen to a preacher listens
    /// before he may convert it (`PREACHEE_CONV_FREQ`, `0x5aa500`), and the
    /// chance he then does, one in so many (`PREACHEE_CONV_CHANCE`,
    /// `0x5aa504`).
    pub listens_for: i16,
    pub converts_one_in: u32,
    /// How many of a tribe's people Invisibility, Shield and Bloodlust
    /// each take at most, and how long each lasts, in eighths of their
    /// turns (`INVIS_NUM_PEOPLE` and so on, `INVISIBLE_COUNT_X8` and so
    /// on).
    pub charm_people: [usize; 3],
    pub charm_for: [u8; 3],
    /// How many times as hard one in a bloodlust strikes, and by how
    /// many halvings what it loses is less (`BLOODLUST_DAMAGE_X`,
    /// `BLOODLUST_HEALTH_X`).
    pub bloodlust_damage: i32,
    pub bloodlust_health: u32,
    /// How many people Hypnotise takes at most, and how long each stays
    /// hypnotised, in eighths of its turns (`HYPNO_NUM_PEOPLE`,
    /// `HYPNO_COUNT_X8`).
    pub hypnotise_people: usize,
    pub hypnotise_for: u8,
    /// How many turns the angel of death lasts (`AOD_DURATION`,
    /// `0x5aa5a4`), and how many it may kill before it goes
    /// (`AOD_KILL_COUNT`, `0x5aa5a0`).
    pub angel_lasts: i16,
    pub angel_kills: u8,
    /// How many people Lightning's bolt kills, less one
    /// (`LIGHTNING_NUM_KILLS`, `0x5aa4d4`).
    pub lightning_kills: u8,
    /// Where the angel of death breathes fire from, flying and swooping:
    /// point 6 of the first frame of the wing-beat of the model that
    /// shows it (game models 70 and 63), scaled by that model's scale
    /// (`0x470780`).
    pub angel_mouths: [[i32; 3]; 2],
    /// The model of the stone heads angels hatch from (game model
    /// `0x9d`), from the level's bank, whose faces its pieces are.
    pub head_model: Option<Shards>,
    /// How high each model reaches, as the game numbers models: the
    /// greatest height of its points (`0x28` of its record). With none
    /// read, nothing stands above the ground.
    pub model_heights: Vec<i16>,
    /// The heights Armageddon raises its arena to, read from the
    /// executable (see [`Rules::take_executable`]): 24 by 24 cells, from
    /// the highest z and x down. With none read, it raises nothing.
    pub arena_heights: Vec<u16>,
    /// The number in the language file of the text of each message a
    /// level's script may show (`0x5ae310`).
    pub message_texts: Vec<u16>,
    /// The number in the language file of the help about each model of
    /// building: the player's own, and another's (`0x5a722c`).
    pub building_help: Vec<[u16; 2]>,
    /// How many turns Land bridge lasts (`0x5aa5a8`), and the most it
    /// moves a grid point's height from where it is towards the height
    /// it raises it to (`0x5aa518`).
    pub bridge_turns: i16,
    /// How many turns a spy takes to put on a disguise
    /// (`SPY_DISGUISE_DELAY`, `0x5aa594`).
    pub spy_disguise_delay: i32,
    pub bridge_most_change: i32,
    /// How much life each kind of person gets back every eighth turn, by
    /// [`PersonKind`] (`0x16` of the people table's row).
    pub heals: [i32; 8],
    /// How many rings of cells round a guard tower each kind of person
    /// inside it watches, by [`PersonKind`] (`0x1e` of the people table's
    /// row).
    pub watches: [i32; 8],
    /// How much wood there is in a full-grown tree of each species.
    pub tree_wood: [i16; 6],
    /// How much a tree's wood grows by every sixteenth turn.
    pub tree_growth: [i16; 6],
    /// How much wood each building takes in all, by
    /// [`BuildingKind::number`].
    pub building_wood: [i16; 16],
    /// How much short of its wood the shape of a building the island of
    /// Atlantis brings up is, by [`BuildingKind::number`].
    pub raised_short: [i16; 16],
    /// How much wood a boat and a balloon take to make, in their huts
    /// (`0x5a794b`, by the vehicle's model).
    pub vehicle_wood: [i16; 2],
    /// How much a new boat and balloon can take (`0x5a7938`, by the
    /// vehicle's model).
    pub vehicle_life: [i16; 2],
    /// How many turns' worth a hut counts up to before it makes a brave,
    /// by its [`BuildingKind::number`] (`0x3c` of the building's row), as
    /// it is for the first band of the tribe's numbers.
    pub sprog_time: [i16; 4],
    /// What the time to make a brave is taken at for each band of the
    /// tribe's numbers, in 256ths (`0x5aa47c`): the bigger the tribe, the
    /// longer.
    pub sprog_bands: [i32; 20],
    /// How many people each hut makes room for in its tribe, by its
    /// [`BuildingKind::number`] (`0x3a` of the building's row).
    pub hut_room: [i16; 4],
    /// What each kind of person counts for in its tribe's numbers, by
    /// [`PersonKind`] (`0x1b` of the people table's row). The balance
    /// file makes it 1 for all but the shaman's (`CONV_BRAVE` and so on).
    pub head_count: [i16; 8],
    /// The mana it costs to train one of each kind of person, by
    /// [`PersonKind`], for a human player and for the computer (`0x20`
    /// and `0x24` of the people table's row).
    pub train_cost: [[i32; 2]; 8],
    /// What that is taken at, in 256ths, by how many of the kind the
    /// tribe has: fewer than 4, 8, 12, 16 and 21, and more (`0x5aa578`).
    pub train_bands: [i32; 6],
    /// The mana a brave brings its tribe when the mana is counted, with
    /// nothing to do and with something (`0x5aa5bc`, `0x5aa5c4`).
    pub brave_mana: [i32; 2],
    /// The same for the other kinds but the shaman (`0x5aa5c0`,
    /// `0x5aa5c8`).
    pub special_mana: [i32; 2],
    /// The mana the shaman brings (`0x5a71cc`).
    pub shaman_mana: i32,
    /// What the mana a tribe's people bring is taken at, in 256ths, for a
    /// human player and for a computer (`0x5aa41c`, `0x5aa420`).
    pub mana_taken_at: [i32; 2],
    /// What a tribe loses of its mana when its shaman dies, and what her
    /// killer gains of it, in 256ths (`SHAMEN_DEAD_MANA_%_LOST` and
    /// `_GAIN`, `0x5aa4e8` and `0x5aa4ec`, percentages in the file).
    pub shaman_dead_lost: i32,
    pub shaman_dead_gain: i32,
    /// The mana every tribe has to begin with (`0x5aa40c`).
    pub start_mana: i32,
    /// The charges of each spell given for the opening phase of a game of
    /// several players (the byte at `0x2e` of its row).
    pub opening_charges: [u8; 32],
    /// The turns that phase lasts (`0x5aa5d4`, in seconds of 12 turns).
    pub opening_turns: u32,
    /// The most mana a computer player's tribe can have (`0x5aa408`).
    pub most_mana: i32,
    /// The flags of each model of scenery (see [`crate::thing::scenery`]).
    pub scenery_flags: [u32; SCENERY_MODELS],
    /// The spells, by model (the table at `0x5a80d0`, `0x3e` bytes a
    /// model); model 0 is none.
    pub spells: [Spell; SPELLS],
    /// How far, in cells, from where a building is laid out another of
    /// its tribe's has to be, less one (`NEAR_BLDG_CELLS`).
    pub near_buildings: i32,
    /// The most the corners of a cell a building is to cover may differ
    /// in height (`BUILD_ALT_DIFF2`), and for a boat hut
    /// (`BOAT_HUT_ALT_DIFF2`).
    pub building_slope: [i32; 2],
    /// How far a spell reaches when cast from each 128 units of height,
    /// up to 7 of them, in 256ths of its range (`0x5aa538`,
    /// `ALT_BAND_n_SPELL_INCR`, a percentage in the file); between two it
    /// is worked out by the way from one to the next.
    pub reach_by_height: [i32; 8],
    /// The turns a firewarrior waits after shooting before it shoots
    /// again (`SW_FIRE_RATE`, `0x5aa46c`), and how much its shot takes
    /// from a building it hits (`SW_BLAST_DAMAGE`, `0x5aa470`); and the
    /// same from a guard tower (`SW_FIRE_RATE_TOWER`, `0x5aa474`, which
    /// the file as the game comes does not name, and
    /// `SW_BLAST_DAMAGE_TOWER`, `0x5aa478`).
    pub fire_rate: u8,
    pub fire_damage: i32,
    pub fire_rate_tower: u8,
    pub fire_damage_tower: i32,
    /// How much further a firewarrior shoots and watches from each 128
    /// units of height, up to 7 of them, in 256ths (`0x5aa558`,
    /// `ALT_BAND_n_SUPER_INCR`, a percentage in the file).
    pub fire_reach_by_height: [i32; 8],
}

/// How many spell models there are, with the 0 that is none.
pub const SPELLS: usize = 22;

/// The most wood in a plant, models 7 and 8 alike (the table of scenery
/// at `0x5a79b4`; constant.dat does not change it), and how much it grows
/// by (at `0x5a79b6`).
pub const PLANT_WOOD: i16 = 100;
pub const PLANT_GROWTH: i16 = 20;

/// What a spell is in the rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spell {
    /// What sort it is (the `u16` at 0 of its row): 0 for none, 1 for one
    /// a tribe may have, 2 for one that may be had only by some means
    /// not ported (bit 1 of `0x89d17d`).
    pub sort: u8,
    /// The mana that buys a charge of it (at 4).
    pub cost: i32,
    /// The most charges it can have (the byte at `0x2d`, or at `0x2e`
    /// when bit `0x20` of `0x89d17c` is set, which is not ported).
    pub most: u8,
    /// How far from the shaman it can be cast (the `i32` at `0x1e`), in
    /// world units on the level.
    pub range: i32,
    /// It follows the thing it is cast at (flag `0x40` of `0x1b`).
    pub follows: bool,
    /// The model of the shot it sends (`0x27`).
    pub shot: u8,
    /// The models of the effects it makes where its shot lands (`0x28`
    /// to `0x2c`, 0 for none).
    pub effects: [u8; 5],
    /// An enemy's shield where its shot lands sends the shot off again
    /// (`0x2f`).
    pub sent_back: bool,
    /// How long it ought to take to charge, in seconds, as the advisor
    /// reckons it (the `i16` at `0x3a`, which the balance file's
    /// `SPELL_X_OPT_S` replaces).
    pub charging_time: i16,
}

/// The names the balance file gives the spells, by model.
const SPELL_NAMES: [&str; SPELLS] = [
    "",
    "BURN",
    "BLAST",
    "BOLT",
    "WWIND",
    "PLAGUE",
    "INVIS",
    "HYPNO",
    "FIREST",
    "GARMY",
    "EROSION",
    "SWAMP",
    "LBRIDGE",
    "AOD",
    "QUAKE",
    "FLATTEN",
    "VOLCANO",
    "CONVERT_WILD",
    "ARMAGEDDON",
    "SHIELD",
    "BLOODLUST",
    "TELEPORT",
];

impl Default for Rules {
    fn default() -> Self {
        Self {
            pace: [40, 64, 48, 48, 64, 32, 56, 140],
            // Read from the executable ([`Rules::take_executable`]).
            run: [0; 8],
            fidget: [0, 12, 12, 0, 0, 24, 0, 0],
            fidget_animation: 712,
            fidget_rounds: [0, 1, 1, 0, 0, 2, 0, 0],
            // (These are the balance file's as the game comes, not what
            // is built in, which has not all been read.)
            carries: [0, 100, 0, 0, 0, 0, 0, 0],
            // The wild man's life and fight damage, and the angel of
            // death's damage, are read from the executable
            // ([`Rules::take_executable`]).
            life: [0, 1400, 1800, 1400, 1400, 1200, 900, 10000],
            fight_damage: [0, 60, 180, 60, 60, 180, 60, 0],
            swarm_hurt: 100,
            smoulders_for: 2000,
            firestorm_turns: 300,
            listens_for: 500,
            converts_one_in: 5,
            charm_people: [10; 3],
            charm_for: [180, 180, 90],
            bloodlust_damage: 2,
            bloodlust_health: 1,
            hypnotise_people: 10,
            hypnotise_for: 25,
            angel_lasts: 2500,
            angel_kills: 40,
            lightning_kills: 16,
            angel_mouths: [[-3, 59, 205], [-3, -36, 200]],
            head_model: None,
            model_heights: Vec::new(),
            arena_heights: Vec::new(),
            message_texts: Vec::new(),
            building_help: Vec::new(),
            bridge_turns: 64,
            spy_disguise_delay: 63,
            bridge_most_change: 256,
            // Read from the executable ([`Rules::take_executable`]).
            heals: [0; 8],
            watches: [0; 8],
            tree_wood: [400; 6],
            tree_growth: [2; 6],
            vehicle_wood: [600, 1000],
            vehicle_life: [8000, 8000],
            building_wood: [
                0, 300, 300, 300, 500, 800, 800, 800, 800, 0, 0, 0, 0, 500, 0, 1100,
            ],
            // Read from the executable ([`Rules::take_executable`]).
            raised_short: [0; 16],
            sprog_time: [0, 600, 500, 400],
            sprog_bands: [0x100; 20],
            hut_room: [0, 3, 5, 7],
            head_count: [0, 1, 3, 3, 3, 6, 0, 0],
            train_cost: [[0; 2]; 8],
            train_bands: [0; 6],
            brave_mana: [4, 15],
            special_mana: [4, 5],
            shaman_mana: 32,
            mana_taken_at: [0x200, 0x40],
            shaman_dead_lost: 0x40,
            shaman_dead_gain: 0,
            start_mana: 42000,
            most_mana: 1_000_000,
            opening_charges: [0; 32],
            opening_turns: 30 * 12,
            // Read from the executable ([`Rules::take_executable`]).
            scenery_flags: [0; SCENERY_MODELS],
            // What each spell is and sends is read from the executable
            // ([`Rules::take_executable`]).
            spells: {
                let costs = [
                    0, 12000, 18000, 27000, 41000, 61000, 67000, 92000, 150000, 205000, 308000,
                    461000, 600000, 680000, 760000, 840000, 920000, 12000, 999999, 18100, 999999,
                    999999,
                ];
                let ranges = [
                    0, 2048, 2048, 6144, 4096, 6144, 4096, 4096, 6144, 4096, 4096, 4096, 5120,
                    3072, 4096, 4096, 3072, 8192, 8192, 2048, 2048, 10240,
                ];
                let mut spells = [Spell::default(); SPELLS];
                for (model, spell) in spells.iter_mut().enumerate().skip(1) {
                    spell.cost = costs[model];
                    spell.range = ranges[model];
                    spell.most = if matches!(model, 17 | 18) { 1 } else { 4 };
                }
                spells
            },
            near_buildings: 3,
            building_slope: [160, 160],
            reach_by_height: [0x100; 8],
            fire_rate: 36,
            fire_damage: 400,
            fire_rate_tower: 36,
            fire_damage_tower: 400,
            fire_reach_by_height: [0x100; 8],
        }
    }
}

impl Rules {
    /// The life a person of a kind is made with, and the most it can
    /// have. The followers' varies (flag 8 at `0x2c` of the people
    /// table's row): a draw makes it between three quarters of the
    /// kind's and all of it, and it is also the most. The others have
    /// the kind's, and no most (0).
    pub fn roll_life(&self, kind: PersonKind, random: &mut Random) -> (i16, i16) {
        let life = self.life[kind as usize];
        if !kind.life_varies() {
            return (life as i16, 0);
        }
        let life = (random.next() % (life / 4) as u32) as i32 + life * 3 / 4;
        (life as i16, life as i16)
    }

    /// The built-in numbers with those of the balance file in their place.
    /// Takes what the game reads from its 3D models (see
    /// [`Rules::angel_mouths`]).
    pub fn take_models(&mut self, bank: &pop_assets::object3d::ModelBank) {
        self.head_model = bank.game_model(0x9d).map(Shards::from);
        for (mouth, model) in self.angel_mouths.iter_mut().zip([70, 63]) {
            let Some(model) = bank.game_model(model) else {
                continue;
            };
            let Some(point) = model.points.get(6) else {
                continue;
            };
            *mouth = point.map(|axis| (axis as i32 * model.scale as i32) >> 8);
        }
        self.model_heights = (0..MODELS)
            .map(|index| bank.game_model(index).map_or(0, |model| model.max[1]))
            .collect();
    }

    /// Takes how long each kind of person fidgets from the animations:
    /// the frames of [`Rules::fidget_animation`] (followed round, as
    /// `0x42c504` counts them) times [`Rules::fidget_rounds`].
    pub fn take_animations(&mut self, animations: &pop_assets::anim::Animations) {
        let Some(frames) = animations.sequences.get(self.fidget_animation) else {
            return;
        };
        for (fidget, rounds) in self.fidget.iter_mut().zip(self.fidget_rounds) {
            *fidget = frames.len() as i16 * rounds;
        }
    }

    /// The flags of a kind of scenery's model.
    pub fn scenery_flags(&self, kind: crate::SceneryKind) -> u32 {
        self.scenery_flags
            .get(kind.model() as usize)
            .copied()
            .unwrap_or(0)
    }

    /// How high a model reaches; see [`Rules::model_heights`].
    pub fn model_height(&self, model: usize) -> i16 {
        self.model_heights.get(model).copied().unwrap_or(0)
    }

    /// Takes what the game has in its executable and in no file: where
    /// Armageddon raises its arena to (`0x59da28`), the flags of each
    /// model of scenery, how much life each kind of person gets back (and
    /// what the balance file does not say of its life and fight), how fast each kind of person runs at the least,
    /// and of each spell
    /// what it is and what it sends (the balance file has its cost, its
    /// charges and its range).
    pub fn take_executable(&mut self, exe: &pop_assets::executable::Executable) {
        for (model, short) in self.raised_short.iter_mut().enumerate() {
            if let Some(bytes) =
                exe.bytes::<2>(BUILDINGS_AT + model as u32 * BUILDING_ROW + RAISED_SHORT_AT)
            {
                *short = i16::from_le_bytes(bytes);
            }
        }
        if let Some(heights) = exe.u16s::<{ ARENA_CELLS * ARENA_CELLS }>(ARENA_HEIGHTS_AT) {
            self.arena_heights = heights.to_vec();
        }
        self.building_help = (0..BUILDING_MODELS as u32)
            .map_while(|model| exe.u16s::<2>(BUILDINGS_AT + model * BUILDING_ROW + HELP_AT))
            .collect();
        if let Some(texts) = exe.u16s::<MESSAGE_TEXTS>(MESSAGE_TEXTS_AT) {
            self.message_texts = texts.to_vec();
        }
        for (model, flags) in self.scenery_flags.iter_mut().enumerate() {
            if let Some(bytes) = exe.bytes::<4>(SCENERY_AT + model as u32 * SCENERY_ROW) {
                *flags = u32::from_le_bytes(bytes);
            }
        }
        for kind in 0..self.heals.len() {
            let Some(row) =
                exe.bytes::<{ PEOPLE_ROW as usize }>(PEOPLE_AT + (kind as u32 + 1) * PEOPLE_ROW)
            else {
                continue;
            };
            self.heals[kind] = row[0x16] as i32;
            self.watches[kind] = row[0x1e] as i32;
            // The balance file has the rest of these.
            if kind == PersonKind::Wild as usize {
                self.life[kind] = i32::from_le_bytes([row[0xc], row[0xd], row[0xe], row[0xf]]);
            }
            if matches!(kind, k if k == PersonKind::Wild as usize || k == PersonKind::AngelOfDeath as usize)
            {
                self.fight_damage[kind] = row[0x17] as i32;
            }
        }
        for (kind, run) in self.run.iter_mut().enumerate() {
            let Some([row]) = exe.bytes::<1>(PEOPLE_AT + (kind as u32 + 1) * PEOPLE_ROW + 2) else {
                continue;
            };
            if let Some(speed) = exe.bytes::<2>(MOVEMENT_AT + row as u32 * MOVEMENT_ROW + RUN_AT) {
                *run = i16::from_le_bytes(speed) as i32;
            }
        }
        if let Some(animation) = exe.bytes::<2>(FIDGET_ANIMATION_AT) {
            self.fidget_animation = u16::from_le_bytes(animation) as usize;
        }
        for (kind, row) in FIDGET_ROWS {
            if let Some([again]) = exe.bytes::<1>(PLAYED_AT + row * PLAYED_ROW + 2) {
                self.fidget_rounds[kind as usize] = again as i8 as i16 + 1;
            }
        }
        for (model, given) in self.opening_charges.iter_mut().enumerate().take(31).skip(1) {
            if let Some([byte]) = exe.bytes::<1>(SPELLS_AT + model as u32 * SPELL_ROW + 0x2e) {
                *given = byte;
            }
        }
        for (model, spell) in self.spells.iter_mut().enumerate().skip(1) {
            let Some(row) =
                exe.bytes::<{ SPELL_ROW as usize }>(SPELLS_AT + model as u32 * SPELL_ROW)
            else {
                continue;
            };
            // Built in, the ghost army (9) is a spell a tribe may have,
            // but where only one plays it is made none of (`0x4c3200`;
            // see `pop_sim::players`).
            spell.sort = if model == 9 { 0 } else { row[0] };
            spell.follows = row[0x1b] & 0x40 != 0;
            spell.shot = row[0x27];
            spell.effects = [row[0x28], row[0x29], row[0x2a], row[0x2b], row[0x2c]];
            spell.sent_back = row[0x2f] != 0;
            if spell.charging_time == 0 {
                spell.charging_time = i16::from_le_bytes([row[0x3a], row[0x3b]]);
            }
        }
    }

    pub fn from_constants(constants: &Constants) -> Self {
        let mut rules = Self::default();
        for (kind, name) in [
            (PersonKind::Brave, "BRAVE_SPEED"),
            (PersonKind::Warrior, "WARRIOR_SPEED"),
            (PersonKind::Preacher, "RELIGIOUS_SPEED"),
            (PersonKind::Spy, "SPY_SPEED"),
            (PersonKind::Firewarrior, "SUPER_WARRIOR_SPEED"),
            (PersonKind::Shaman, "MEDICINE_MAN_SPEED"),
        ] {
            if let Some(pace) = constants.get(name) {
                rules.pace[kind as usize] = pace as i32;
            }
        }
        for (kind, name) in [
            (PersonKind::Brave, "WOOD_BRAVE"),
            (PersonKind::Warrior, "WOOD_WARR"),
            (PersonKind::Preacher, "WOOD_PREACH"),
            (PersonKind::Spy, "WOOD_SPY"),
            (PersonKind::Firewarrior, "WOOD_SWARR"),
            (PersonKind::Shaman, "WOOD_SHAMAN"),
        ] {
            if let Some(wood) = constants.get(name) {
                rules.carries[kind as usize] = wood as i16;
            }
        }
        for (kind, name) in [
            (PersonKind::Brave, "LIFE_BRAVE"),
            (PersonKind::Warrior, "LIFE_WARR"),
            (PersonKind::Preacher, "LIFE_PREACH"),
            (PersonKind::Spy, "LIFE_SPY"),
            (PersonKind::Firewarrior, "LIFE_SWARR"),
            (PersonKind::Shaman, "LIFE_SHAMEN"),
            (PersonKind::AngelOfDeath, "LIFE_AOD"),
        ] {
            if let Some(life) = constants.get(name) {
                rules.life[kind as usize] = life as i32;
            }
        }
        for (kind, name) in [
            (PersonKind::Brave, "FIGHT_DAMAGE_BRAVE"),
            (PersonKind::Warrior, "FIGHT_DAMAGE_WARR"),
            (PersonKind::Preacher, "FIGHT_DAMAGE_PREACH"),
            (PersonKind::Spy, "FIGHT_DAMAGE_SPY"),
            (PersonKind::Firewarrior, "FIGHT_DAMAGE_SWARR"),
            (PersonKind::Shaman, "FIGHT_DAMAGE_SHAMEN"),
        ] {
            if let Some(damage) = constants.get(name) {
                rules.fight_damage[kind as usize] = damage as i32;
            }
        }
        if let Some(hurt) = constants.get("SWARM_PERSON_DAMAGE") {
            rules.swarm_hurt = hurt as i32;
        }
        if let Some(turns) = constants.get("SW_BLDG_DAMAGE_DELAY") {
            rules.smoulders_for = turns as u16;
        }
        if let Some(turns) = constants.get("PREACHEE_CONV_FREQ") {
            rules.listens_for = turns as i16;
        }
        if let Some(chance) = constants.get("PREACHEE_CONV_CHANCE") {
            rules.converts_one_in = (chance as u32).max(1);
        }
        for (index, (people, turns)) in [
            ("INVIS_NUM_PEOPLE", "INVISIBLE_COUNT_X8"),
            ("SHIELD_NUM_PEOPLE", "SHIELD_COUNT_X8"),
            ("BLOODLUST_NUM_PEOPLE", "BLOODLUST_COUNT_X8"),
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(people) = constants.get(people) {
                rules.charm_people[index] = people as usize;
            }
            if let Some(turns) = constants.get(turns) {
                rules.charm_for[index] = turns as u8;
            }
        }
        if let Some(people) = constants.get("HYPNO_NUM_PEOPLE") {
            rules.hypnotise_people = people as usize;
        }
        if let Some(turns) = constants.get("HYPNO_COUNT_X8") {
            rules.hypnotise_for = turns as u8;
        }
        if let Some(turns) = constants.get("AOD_DURATION") {
            rules.angel_lasts = turns as i16;
        }
        if let Some(kills) = constants.get("AOD_KILL_COUNT") {
            rules.angel_kills = kills as u8;
        }
        if let Some(kills) = constants.get("LIGHTNING_NUM_KILLS") {
            rules.lightning_kills = kills as u8;
        }
        if let Some(times) = constants.get("BLOODLUST_DAMAGE_X") {
            rules.bloodlust_damage = times as i32;
        }
        if let Some(halvings) = constants.get("BLOODLUST_HEALTH_X") {
            rules.bloodlust_health = halvings as u32;
        }
        if let Some(turns) = constants.get("FIRESTORM_DURATION") {
            rules.firestorm_turns = turns as i16;
        }
        if let Some(turns) = constants.get("SPY_DISGUISE_DELAY") {
            rules.spy_disguise_delay = turns as i32;
        }
        if let Some(turns) = constants.get("LAND_BRIDGE_DURATION") {
            rules.bridge_turns = turns as i16;
        }
        if let Some(change) = constants.get("LAND_BRIDGE_MAX_CHANGE") {
            rules.bridge_most_change = change as i32;
        }
        for species in 0..6 {
            if let Some(wood) = constants.get(&format!("TREE{}_WOOD_VALUE", species + 1)) {
                rules.tree_wood[species] = wood as i16;
            }
            if let Some(growth) = constants.get(&format!("TREE{}_WOOD_GROW", species + 1)) {
                rules.tree_growth[species] = growth as i16;
            }
        }
        for (kind, name) in [
            (BuildingKind::SmallHut, "WOOD_HUT_1"),
            (BuildingKind::MediumHut, "WOOD_HUT_2"),
            (BuildingKind::LargeHut, "WOOD_HUT_3"),
            (BuildingKind::GuardTower, "WOOD_DRUM_TOWER"),
            (BuildingKind::Temple, "WOOD_TEMPLE"),
            (BuildingKind::SpyTrainer, "WOOD_SPY_HUT"),
            (BuildingKind::WarriorTrainer, "WOOD_WARRIOR"),
            (BuildingKind::FirewarriorTrainer, "WOOD_SUPER"),
            (BuildingKind::BoatHut, "WOOD_BOAT_1"),
            // (`WOOD_AIR_1` goes to the row after the balloon hut's, model
            // 16, so the balloon hut keeps its built-in 1100.)
        ] {
            if let (Some(wood), Some(row)) = (
                constants.get(name),
                rules.building_wood.get_mut(kind.number() as usize),
            ) {
                *row = wood as i16;
            }
        }
        for (index, name) in ["WOOD_VEHICLE_BOAT1", "WOOD_VEHICLE_AIRSHIP_1"]
            .iter()
            .enumerate()
        {
            if let Some(wood) = constants.get(name) {
                rules.vehicle_wood[index] = wood as i16;
            }
        }
        for (index, name) in ["VEHICLE_LIFE_BOAT", "VEHICLE_LIFE_BALLOON"]
            .iter()
            .enumerate()
        {
            if let Some(life) = constants.get(name) {
                rules.vehicle_life[index] = life as i16;
            }
        }
        for hut in 1..4 {
            if let Some(time) = constants.get(&format!("HUT{hut}_SPROG_TIME")) {
                rules.sprog_time[hut] = time as i16;
            }
            if let Some(room) = constants.get(&format!("MAX_POP_VALUE__HUT_{hut}")) {
                rules.hut_room[hut] = room as i16;
            }
        }
        for (index, name) in ["MANA_IDLE_BRAVES", "MANA_BUSY_BRAVES"].iter().enumerate() {
            if let Some(mana) = constants.get(name) {
                rules.brave_mana[index] = mana as i32;
            }
        }
        for (index, name) in ["MANA_IDLE_SPECIALS", "MANA_BUSY_SPECIALS"]
            .iter()
            .enumerate()
        {
            if let Some(mana) = constants.get(name) {
                rules.special_mana[index] = mana as i32;
            }
        }
        for (kind, name) in [
            (PersonKind::Brave, "CONV_BRAVE"),
            (PersonKind::Warrior, "CONV_WARR"),
            (PersonKind::Preacher, "CONV_PREACH"),
            (PersonKind::Spy, "CONV_SPY"),
            (PersonKind::Firewarrior, "CONV_SWARR"),
        ] {
            if let Some(count) = constants.get(name) {
                rules.head_count[kind as usize] = count as i16;
            }
        }
        for (kind, name) in [
            (PersonKind::Warrior, "WARR"),
            (PersonKind::Preacher, "PREACH"),
            (PersonKind::Spy, "SPY"),
            (PersonKind::Firewarrior, "SWARR"),
        ] {
            for (player, prefix) in ["HUMAN", "CP"].iter().enumerate() {
                if let Some(cost) = constants.get(&format!("{prefix}_TRAIN_MANA_{name}")) {
                    rules.train_cost[kind as usize][player] = cost as i32;
                }
            }
        }
        for (band, name) in ["00_03", "04_07", "08_11", "12_15", "16_20", "21+"]
            .iter()
            .enumerate()
        {
            if let Some(percent) = constants.get(&format!("TRAIN_MANA_BAND_{name}")) {
                rules.train_bands[band] = (percent * 0x100 / 100) as i32;
            }
        }
        if let Some(mana) = constants.get("MANA_F_SHAMEN") {
            rules.shaman_mana = mana as i32;
        }
        if let Some(mana) = constants.get("START_MANA") {
            rules.start_mana = mana as i32;
        }
        if let Some(seconds) = constants.get("LSME_DURATION_SECS") {
            rules.opening_turns = seconds as u32 * 12;
        }
        if let Some(mana) = constants.get("MAX_MANA") {
            rules.most_mana = mana as i32;
        }
        for (index, name) in ["HUMAN_MANA_ADJUST", "COMPUTER_MANA_ADJUST"]
            .iter()
            .enumerate()
        {
            if let Some(percent) = constants.get(name) {
                rules.mana_taken_at[index] = (percent * 0x100 / 100) as i32;
            }
        }
        if let Some(percent) = constants.get("SHAMEN_DEAD_MANA_%_LOST") {
            rules.shaman_dead_lost = (percent * 0x100 / 100) as i32;
        }
        if let Some(percent) = constants.get("SHAMEN_DEAD_MANA_%_GAIN") {
            rules.shaman_dead_gain = (percent * 0x100 / 100) as i32;
        }
        // Each spell by the names the file gives its cost and its most
        // charges.
        for (model, (cost, most)) in [
            ("BURN", "BURN"),
            ("BLAST", "BLAST"),
            ("BOLT", "BOLT"),
            ("WWIND", "WWIND"),
            ("PLAGUE", "PLAGUE"),
            ("INVIS", "INVIS"),
            ("HYPNO", "HYPNO"),
            ("FIREST", "FIREST"),
            ("GARMY", "GARMY"),
            ("EROSION", "EROSION"),
            ("SWAMP", "SWAMP"),
            ("LBRIDGE", "LBRIDGE"),
            ("AOD", "AOD"),
            ("QUAKE", "QUAKE"),
            ("FLATTEN", "FLATTEN"),
            ("VOLCANO", "VOLCANO"),
            ("CONVERT_WILD", "CONVERT"),
            ("ARMAGEDDON", "ARMA"),
            ("SHIELD", "SHIELD"),
            ("BLOODLUST", "BLOODLUST"),
            ("TELEPORT", "TELEPORT"),
        ]
        .iter()
        .enumerate()
        {
            let spell = &mut rules.spells[model + 1];
            if let Some(cost) = constants.get(&format!("SPELL_{cost}")) {
                spell.cost = cost as i32;
            }
            if let Some(most) = constants.get(&format!("SP_1_OFF_MAX_{most}")) {
                spell.most = most as u8;
            }
            if let Some(seconds) = constants.get(&format!("SPELL_{cost}_OPT_S")) {
                spell.charging_time = seconds as i16;
            }
        }
        if let Some(cells) = constants.get("NEAR_BLDG_CELLS") {
            rules.near_buildings = cells as i32;
        }
        for (index, name) in ["BUILD_ALT_DIFF2", "BOAT_HUT_ALT_DIFF2"].iter().enumerate() {
            if let Some(slope) = constants.get(name) {
                rules.building_slope[index] = slope as i32;
            }
        }
        for (model, name) in SPELL_NAMES.iter().enumerate().skip(1) {
            if let Some(range) = constants.get(&format!("SP_W_RANGE_{name}")) {
                rules.spells[model].range = range as i32;
            }
        }
        // The file has them as percentages.
        for (band, reach) in rules.reach_by_height.iter_mut().enumerate() {
            if let Some(percent) = constants.get(&format!("ALT_BAND_{band}_SPELL_INCR")) {
                *reach = (percent * 0x100 / 100) as i32;
            }
        }
        if let Some(rate) = constants.get("SW_FIRE_RATE") {
            rules.fire_rate = rate as u8;
        }
        if let Some(damage) = constants.get("SW_BLAST_DAMAGE") {
            rules.fire_damage = damage as i32;
        }
        if let Some(rate) = constants.get("SW_FIRE_RATE_TOWER") {
            rules.fire_rate_tower = rate as u8;
        }
        if let Some(damage) = constants.get("SW_BLAST_DAMAGE_TOWER") {
            rules.fire_damage_tower = damage as i32;
        }
        for (band, reach) in rules.fire_reach_by_height.iter_mut().enumerate() {
            if let Some(percent) = constants.get(&format!("ALT_BAND_{band}_SUPER_INCR")) {
                *reach = (percent * 0x100 / 100) as i32;
            }
        }
        for (band, row) in rules.sprog_bands.iter_mut().enumerate() {
            let name = format!("SPROG%_POP_BAND_{:02}_{:02}%", band * 5, band * 5 + 4);
            if let Some(percent) = constants.get(&name) {
                *row = (percent * 0x100 / 100) as i32;
            }
        }
        rules
    }

    /// How long a hut of a kind takes to make a brave for a tribe whose
    /// people count for so many (`0x41b3f0`): its time, taken at the
    /// tribe's band, which goes by tens.
    pub fn sprog_time(&self, kind: BuildingKind, heads: i32) -> i32 {
        let band = ((heads * 4 + 4) * 5 / 200).clamp(0, 19) as usize;
        let time = self
            .sprog_time
            .get(kind.number() as usize)
            .copied()
            .unwrap_or(0);
        (self.sprog_bands[band] * time as i32) >> 8
    }

    /// The wood in a new thing of a class, if it is of a class that has
    /// any: a tree is full grown, and so is a plant. (How much is in a new pile of wood
    /// depends on what was left there.)
    pub fn timber(&self, class: ThingClass) -> Option<Timber> {
        match class {
            ThingClass::Scenery(SceneryKind::Tree(species)) => Some(Timber::new(
                self.tree_wood.get(species as usize).copied().unwrap_or(0),
            )),
            ThingClass::Scenery(SceneryKind::WoodPile) => Some(Timber::default()),
            ThingClass::Scenery(SceneryKind::Plant(_)) => Some(Timber::new(PLANT_WOOD)),
            _ => None,
        }
    }

    /// How much wood a building takes in all.
    pub fn wood_for(&self, kind: BuildingKind) -> i16 {
        self.building_wood
            .get(kind.number() as usize)
            .copied()
            .unwrap_or(0)
    }

    /// The speed for a new stretch of walking. One draw.
    pub fn roll_speed(&self, kind: PersonKind, random: &mut Random) -> i32 {
        let pace = self.pace[kind as usize];
        pace + (random.next() % (pace as u32 >> 2).max(1)) as i32
    }

    /// Draws a walking speed for a person: one in a bloodlust walks twice
    /// as fast (flag `0x80000` of `0x14`, everywhere a speed is drawn).
    pub fn roll_speed_for(&self, kind: PersonKind, bloodlust: bool, random: &mut Random) -> i32 {
        let speed = self.roll_speed(kind, random);
        if bloodlust { speed * 2 } else { speed }
    }

    /// Draws a running speed for a kind of person, as for walking.
    pub fn roll_run(&self, kind: PersonKind, random: &mut Random) -> i32 {
        let run = self.run[kind as usize];
        run + (random.next() % (run as u32 >> 2).max(1)) as i32
    }
}
