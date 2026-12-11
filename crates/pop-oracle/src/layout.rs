//! Where the original keeps its state in memory.
//!
//! Everything here was found by observation in Drydock and holds for one
//! executable only: `D3DPopTB.exe` of the GOG 1.02 release. See
//! `docs/original-engine.md` for how each address was found.

pub const EXE: &str = "D3DPopTB.exe";
pub const EXE_SHA256: &str = "815ba8a550f571c38b602cf3386f65aab942667a4a2d9c7096b3660deac2eacd";

/// The call that exchanges the players' command packets, at the top of each
/// pass of the turn loop. Stopping here with a new value in [`GAME_TURN`]
/// sees the world exactly between two turns.
pub const TURN_LOOP: u32 = 0x4a5946;
/// Just after that call: `al` says whether the turn will run, and the
/// packets it will act on are in [`PACKETS`].
pub const AFTER_EXCHANGE: u32 = 0x4a594b;
/// Past the turns the loop runs of a pass.
pub const TURNS_RUN: u32 = 0x4a59bc;
/// In the function that gives one thing its turn, where `esi` has just
/// been set to the thing.
pub const THING_TURN: u32 = 0x4ed707;
/// This turn's command packet of each player, [`PACKET_SIZE`] bytes apiece:
/// turn (`u32`), two `u32` arguments, the command type, two more bytes.
pub const PACKETS: u32 = 0x89d18c;
pub const PACKET_SIZE: u32 = 15;
/// The hints already shown to the player, a bit a hint (`u32`). A hint
/// opens a window that pauses the game (the first, `0x25d`, from world
/// turn 1440), so the oracle marks them all shown as the level starts.
pub const HINTS_SHOWN: u32 = 0x89b739;
/// The window open over the game (byte): 2 or 3 while one is, which
/// pauses the game. A level's script opens one to show a message (opcode
/// `0x94` of `0x48cc60`, through `0x430bd0` and `0x4314c0`), which hints
/// being shown does not stop.
pub const WINDOW: u32 = 0x89bb81;
/// The game's flags (`u32`); bit 2 is set while it is paused.
pub const GAME_FLAGS: u32 = 0x89c661;
/// The functions of a level's set-up that go by it: the placing of the
/// level's things, the alliances, the spells' sorts, the tribes' spells
/// and the computer players.
pub const SET_UP: [u32; 4] = [0x484a10, 0x516eb0, 0x4c3200, SPELL_SET_UP];
/// The set-up function that readies each tribe's spells. The one that
/// readies each tribe's record (`0x42b660`) is not among them: with the
/// flag set there the level does not start.
pub const SPELL_SET_UP: u32 = 0x42ca00;
/// What the level has of spells and buildings, a word each, and the same
/// at the start of each tribe's record of what it has.
/// Where the level's load asks whether the opening phase is to begin
/// (`0x41c140`), and where it goes on from that; and the bit of what was
/// set up before the game that says so.
pub const OPENING_STARTS: [u32; 2] = [0x42b501, 0x42b518];
pub const HEADER_FLAGS: u32 = 0x89b7a3;
pub const HEADER_OPENING: u32 = 8;
pub const LEVEL_CHOICES: u32 = 0x89b741;
pub const TRIBE_CHOICES: u32 = 0x96070a;
pub const TRIBE_CHOICES_SIZE: u32 = 0x38;
/// Of them, set in a game of several players.
pub const SEVERAL: u32 = 8;
/// Each tribe's team in such a game, a byte each, 1 for none.
pub const TEAMS: u32 = 0x8956b7;
pub const PAUSED: u32 = 2;
/// Number of turns simulated so far (`u32`).
pub const GAME_TURN: u32 = 0x89d184;
/// The simulation's random seed (`u32`). Each draw is
/// `seed = (seed * 9377 + 9439).rotate_right(13)`.
pub const RNG_SEED: u32 = 0x89d178;
/// The seed the sounds draw from, which the game draws from too.
pub const SOUND_SEED: u32 = 0x89bc72;

/// Heads of the lists of free slots (the high pool, then the low) and of
/// the slots whose things have gone but which are not free yet. A list
/// goes on through the pointer at 4 of each record.
pub const FREE_HIGH: u32 = 0x89031c;
pub const FREE_LOW: u32 = 0x890320;
pub const LEAVING: u32 = 0x890328;
/// How many things of each type have been made (a byte a type), and the
/// count that sends every other tree to the low pool.
pub const MADE: u32 = 0x96eac1;
pub const MADE_TYPES: usize = 12;
pub const TREES_MADE: u32 = 0x96ead5;

/// The table of things: [`THING_SLOTS`] records of [`THING_SIZE`] bytes.
/// Slot 0 is never used.
pub const THINGS: u32 = 0x8e0428;
pub const THING_SIZE: usize = 0xb3;
pub const THING_SLOTS: usize = 2000;

/// The four tribes' records, [`TRIBE_SIZE`] bytes each, in the order blue,
/// red, yellow, green.
pub const TRIBES: u32 = 0x89d1c8;
pub const TRIBE_SIZE: usize = 0xc65;
pub const TRIBE_COUNT: usize = 4;

/// What spells and buildings each tribe has, [`SPELLS_SIZE`] bytes a
/// tribe in the same order: the level header's first `0x38` bytes as the
/// tribe has them (`0x96070a`).
pub const SPELLS: u32 = 0x96070a;
pub const SPELLS_SIZE: usize = 0x38;

/// The computer players' attributes, [`ATTRIBUTES_SIZE`] bytes a tribe in
/// the same order, straight after [`SPELLS`] (`0x9607ea`).
pub const ATTRIBUTES: u32 = 0x9607ea;
pub const ATTRIBUTES_SIZE: usize = 0x30;

/// The computer players' scripts, [`SCRIPT_SIZE`] bytes a tribe in the same
/// order (`0x95d7b2`; blue's is never used); a script's own variables are
/// [`SCRIPT_VARIABLES_SIZE`] bytes at [`SCRIPT_VARIABLES`] in it.
pub const SCRIPTS: u32 = 0x95d7b2;
pub const SCRIPT_SIZE: u32 = 0x3108;
pub const SCRIPT_VARIABLES: u32 = 0x3000;
pub const SCRIPT_VARIABLES_SIZE: usize = 0x100;

/// The orders people are carrying out: [`ORDER_SLOTS`] records of
/// [`ORDER_SIZE`] bytes, shared by everyone who was given the same order.
/// Each person keeps the slots of up to eight of them at `0x8b`.
pub const ORDERS: u32 = 0x938830;
pub const ORDER_SIZE: usize = 10;
pub const ORDER_SLOTS: usize = 800;

/// The routes people walk: [`ROUTE_SLOTS`] records of [`ROUTE_SIZE`] bytes
/// from slot 1 on. A record has the number of people walking it (`i16`)
/// at 0, where it starts and ends (x and z in quarters of cells) at 4 and
/// 8, its places (four bytes each, x and z first) from 12 and how many
/// they are in its last byte.
pub const ROUTES: u32 = 0x955c96;
pub const ROUTE_SIZE: usize = 0x6d;
pub const ROUTE_SLOTS: usize = 400;
/// Three `i16`: the slot last given to a new route, the slot of the route
/// last set out on, and how many routes are walked.
pub const ROUTE_COUNTS: u32 = 0x9557ac;
/// How many searches for a way each tribe has made this turn (`i16` each).
pub const ROUTE_SEARCHES: u32 = 0x9557b6;
/// The searches that found no way: [`DEAD_ENDS`] records of
/// [`DEAD_END_SIZE`] bytes, with the turns each is remembered for yet
/// (`i16`) at 0, the cell it was from at 2 and 3 and the cell it was to at
/// 6 and 7.
pub const DEAD_ENDS_AT: u32 = 0x955bd9;
pub const DEAD_END_SIZE: usize = 10;
pub const DEAD_ENDS: usize = 8;

/// The land: a record of [`CELL_SIZE`] bytes for each of the 128 x 128
/// cells, row by row along x. The height of the cell's corner is an `i16`
/// at 4, and the lowest bit of the flags at 0 says which way the cell is
/// folded into two triangles.
pub const CELLS: u32 = 0x8a03e4;
pub const CELL_SIZE: usize = 16;
pub const CELL_COUNT: usize = 128 * 128;

/// One record of the things table, with the fields understood so far.
pub struct Thing<'a> {
    pub slot: usize,
    pub raw: &'a [u8],
}

/// How many wild men were in each of the world's 64 squares at the last
/// count, a byte each.
pub const WILD_ZONES: u32 = 0x8e03e4;
/// Whom the path routines last worked for: a thing's address.
pub const LAST_WALKER: u32 = 0x9557c8;

/// The searches for wood: twelve `i32` of counts, then, a little after,
/// the searches themselves.
pub const WOOD_COUNTS: u32 = 0x93a770;
pub const WOOD_SEARCHES: u32 = 0x93a7a0;
pub const WOOD_SEARCH_SIZE: usize = 0x18;
pub const WOOD_SEARCH_COUNT: usize = 120;
/// And the places on their lists, each list linked through pointers.
pub const WOOD_PLACES: u32 = 0x93b2e0;
pub const WOOD_PLACE_SIZE: usize = 0xe;
pub const WOOD_PLACE_COUNT: usize = 0x1e00;

impl<'a> Thing<'a> {
    /// The things in use among the bytes of the whole table.
    pub fn in_table(table: &'a [u8]) -> impl Iterator<Item = Thing<'a>> {
        table
            .chunks_exact(THING_SIZE)
            .enumerate()
            .map(|(slot, raw)| Thing { slot, raw })
            .filter(|thing| thing.kind() != 0)
    }

    fn u16_at(&self, offset: usize) -> u16 {
        u16::from_le_bytes([self.raw[offset], self.raw[offset + 1]])
    }

    /// Facing, 2048 to a full turn.
    pub fn angle(&self) -> u16 {
        self.u16_at(0x26)
    }

    /// The `Type` byte, as in level files (1 person, 2 building, ...).
    pub fn kind(&self) -> u8 {
        self.raw[0x2a]
    }

    pub fn model(&self) -> u8 {
        self.raw[0x2b]
    }

    pub fn state(&self) -> u8 {
        self.raw[0x2c]
    }

    /// Owning tribe, -1 for none.
    pub fn owner(&self) -> i8 {
        self.raw[0x2f] as i8
    }

    /// World position: `x`, `z` and height.
    pub fn position(&self) -> (u16, u16, u16) {
        (self.u16_at(0x3d), self.u16_at(0x3f), self.u16_at(0x41))
    }
}
