//! Where the wood is, for those who fetch it.
//!
//! The original does not have a builder look about for a tree. For the
//! yard of every building that wood is being fetched to it keeps a
//! search: a list of the places with wood near the yard, the nearest
//! first, found a ring of cells at a time over several turns, and then
//! checked one by one for a way there. What a builder is sent to is the
//! first on the list. `docs/original-engine.md` has the details under
//! "Finding wood"; the doing of it is in `pop-sim`.

use crate::{Quarter, ThingId, Tribe};

/// How many searches there can be.
pub const SEARCHES: usize = 120;
/// How many places with wood all the searches can list between them.
pub const MOST_PLACES: usize = 0x1e00;

/// A place with wood on a search's list: a block of two cells by two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The block's first cell.
    pub block: Quarter,
    /// How far it is from the yard: at first as the crow flies, then,
    /// once a way has been looked for, along that.
    pub distance: i16,
    /// A way there has been looked for.
    pub checked: bool,
    /// And none was found, or none that is safe.
    pub unreachable: bool,
}

/// The slot a thing keeps for the search it asked last when it has asked
/// none.
pub const NO_SEARCH: u8 = 0xff;

/// The search for wood near one yard.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Search {
    pub used: bool,
    /// It is still going through the rings of cells round the yard.
    pub searching: bool,
    /// How many goes at the rings it has had, and how many it gets.
    pub step: u8,
    pub steps: u8,
    /// Whose it is: the tribe of whoever asked last.
    pub tribe: Option<Tribe>,
    /// The yard's cell.
    pub cell: Quarter,
    /// Which way the building faces: each ring is begun from there.
    pub angle: i32,
    /// How many of its places no way has been looked for to yet.
    pub unchecked: i16,
    /// Turns since a place was last asked for, which nothing reads.
    pub age: i16,
    /// The same, and with nobody asking for long enough it is dropped.
    pub idle: i16,
    /// Who asked last. The ways to the places are looked for as for it.
    pub asker: Option<ThingId>,
    /// Some place on the list can be got to.
    pub reachable: bool,
    /// And there is one that is not the yard's own cell.
    pub elsewhere: bool,
    /// The places, the nearest first.
    pub places: Vec<Place>,
}

/// All the searches for wood, and how the work on them is spread over
/// the turns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WoodFinder {
    pub searches: Vec<Search>,
    /// How many searches are in use, and how many of them are still
    /// going through their rings.
    pub live: i32,
    pub searching: i32,
    /// How many places, over all the searches, no way has been looked
    /// for to yet.
    pub unchecked: i32,
    /// Every so many turns the searches get some goes at their rings
    /// between them, and so many places are checked.
    pub search_every: i32,
    pub check_every: i32,
    pub goes: i32,
    pub checks: i32,
    /// Turns until the next of each.
    pub until_search: i32,
    pub until_check: i32,
    /// The search whose go it is next, and the one to be checked next.
    pub next_search: i32,
    pub next_check: i32,
}

impl Default for WoodFinder {
    fn default() -> Self {
        Self {
            searches: vec![Search::default(); SEARCHES],
            live: 0,
            searching: 0,
            unchecked: 0,
            search_every: 0,
            check_every: 0,
            goes: 0,
            checks: 0,
            until_search: 0,
            until_check: 0,
            next_search: 0,
            next_check: 0,
        }
    }
}

impl WoodFinder {
    /// How many places are on the lists of all the searches.
    pub fn places(&self) -> usize {
        self.searches.iter().map(|search| search.places.len()).sum()
    }

    /// Sets how the work is spread over the turns: the more places are
    /// waiting to be checked, the more of the turns' time goes to that.
    pub fn pace(&mut self) {
        self.search_every = 1;
        self.goes = 2;
        (self.check_every, self.checks) = match self.unchecked {
            1000.. => (1, 3),
            500.. => (1, 2),
            300.. => (1, 1),
            _ => (3, 1),
        };
    }
}

/// The wood in a tree or in a pile of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Timber {
    /// A hundred to the log.
    pub wood: i16,
    /// How many are on their way to take some.
    pub takers: u8,
    /// Counts down from when one last set out for it. When it is used
    /// up, those who never came are forgotten, one a turn.
    pub cooling: u8,
    /// There is one on the way for every log of it, and nobody else is
    /// sent.
    pub spoken_for: bool,
    /// The ground under it has just changed.
    pub shaken: bool,
    /// The hot ground under it has scorched it (flag 8 at `0x0c`): a tree
    /// or plant standing catches fire on its turn.
    pub scorched: bool,
    /// It is on fire, having been pulled up (scenery state 5).
    pub burning: Option<Burning>,
    /// A tree or plant not on land, sinking into the sea (scenery state
    /// 2).
    pub sinking: bool,
    /// For a pile, the turns it has lain (`0x99`): it rots away when they
    /// come to 10800.
    pub lain: i32,
    /// For a pile, how it is caught up in a whirlwind, or flies after
    /// being thrown out of one.
    pub aloft: Aloft,
}

/// A pile of wood off the ground: caught up in a whirlwind, and thrown
/// out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Aloft {
    /// The whirlwind it is caught up in (`0x91`), and how far round in it
    /// it has gone (`0x2d`).
    pub whirled_by: Option<ThingId>,
    pub stage: u8,
    /// It is off the ground (flag `0x400` at `0x10`), held where the
    /// whirlwind puts it (flag `0x4000` at `0x0c`), thrown out of it (flag
    /// `0x2000`), and slides about until it finds its footing (flag
    /// `0x80000`).
    pub airborne: bool,
    pub held: bool,
    pub thrown: bool,
    pub sliding: bool,
    /// How far it moved in its last turn, along x, up and along z
    /// (`0x49`).
    pub velocity: [i32; 3],
}

/// Scenery on fire (state 5): it makes a fire where it stands, and then
/// burns away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Burning {
    /// Turns left until it is gone (`0x7c`).
    pub left: i16,
    /// It has made its fire (stage 1).
    pub lit: bool,
}

/// What a fire (scenery model 10, state 3) is in the middle of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flame {
    /// Turns left until it goes out (`0x7c`).
    pub left: i16,
    /// The ground under it has just changed (flag 4 at `0x0c`).
    pub shaken: bool,
    /// It leaves a mark on the ground as it goes out (bit `0x10` of
    /// `0x90`).
    pub marks: bool,
    /// It sends up smoke (bit 1 of `0x90` clear).
    pub smokes: bool,
}

impl Timber {
    pub fn new(wood: i16) -> Self {
        Self {
            wood,
            ..Self::default()
        }
    }
}

/// What a tree that is cut down leaves in its place, from which a new
/// one grows in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stump {
    /// The model of the tree it was.
    pub tree: u8,
    /// Turns until a tree grows from it.
    pub left: i32,
}

/// How many places a [`WoodWanted`] keeps.
pub const WANTS: usize = 16;

/// What one fetching wood from about a place, with no order after to
/// bring it in itself, asks where to take it (type 10, model 18, state
/// 17): the buildings and shapes of its tribe near that place that want
/// wood, nearest first, and how many loads each has been sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WoodWanted {
    /// It is to look again on its next turn (`0x66`).
    pub look_again: bool,
    /// How many of the places it goes through (`0x61`). As in the
    /// original, it counts every one found, up to [`WANTS`], even those
    /// left out of the list.
    pub count: i16,
    /// The places, four bytes each from `0x68`.
    pub wants: [Want; WANTS],
}

/// A building or shape wanting wood, as a [`WoodWanted`] keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Want {
    pub thing: Option<ThingId>,
    /// Loads of wood it wants (a load is 100, rounded up).
    pub loads: i8,
    /// Loads sent to it, counting from what it had.
    pub sent: i8,
}
