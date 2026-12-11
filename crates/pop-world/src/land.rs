//! The deformable landscape.

use crate::{MAP_SIZE, ThingId, Tribe, WorldPos};

/// Ground heights on the wrapping 128x128 grid. Height zero is sea level;
/// there is no terrain below it.
///
/// Every mutation bumps [`Land::revision`], which is how observers (the
/// renderer, path finding caches...) learn that they are out of date without
/// the simulation knowing they exist.
#[derive(Debug, Clone)]
pub struct Land {
    heights: Vec<u16>,
    /// Per cell, whether it is folded along the line between its x+1 and its
    /// z+1 corner rather than between the other two.
    folds: Vec<bool>,
    /// Which cells were shallows when they were last set up (flag
    /// `0x1000000`). See [`Land::is_shallows`].
    shallows: Vec<bool>,
    /// Per cell, which of its corners were near land when it was last set
    /// up (its kind, at `0x8a03f0`). See [`Land::is_all_land`].
    kinds: Vec<[bool; 4]>,
    /// Per cell, whether something stands there that nobody walks
    /// through: a stone head or a portal (flag `0x80000`).
    blocked: Vec<bool>,
    /// Per cell, the building that stands there, if one does.
    built: Vec<Option<Built>>,
    /// Per cell, the slot of the building, or of the shape of one being
    /// built, that has taken it; 0 for none.
    taken: Vec<u16>,
    /// Per cell, the tribe whose reincarnation site it is about (flag
    /// `0x10000`, and the tribe plus one in the low four bits of `0x0b`).
    sites: Vec<Option<Tribe>>,
    /// Per cell, whether it is the yard of a shape (flag `0x4000`).
    yards: Vec<bool>,
    /// Per cell, whether a building has taken it as its own (flag
    /// `0x200`), as its setting up, its finishing or its being built
    /// again does; a building pulled down frees it. Unlike
    /// [`Land::built`], a building that grows out of another does not
    /// have it where the other stood until it is finished.
    standing: Vec<bool>,
    /// Per cell, whether the ground has moved under the building there
    /// since it last saw to it (flag `0x20000`).
    moved_under: Vec<bool>,
    /// Per cell, a bit for each tribe whose buildings reach it, the land
    /// it may build on (the high four bits of `0x0f`).
    builders: Vec<u8>,
    /// Per quarter of a cell, whether the ground there can be walked on
    /// (bit 1, the map at `0x96aaba`) and whether it is gentle (bit 2,
    /// `0x96caba`), as last judged. See [`Land::footing`].
    fit: Vec<u8>,
    /// Per cell, how steep it is (`0x0a`): the highest of its corner and
    /// the eight round it less the lowest, over 8, at least 1 and at most
    /// 127; 0 if all nine are at sea level. Worked out as it is set up,
    /// unless it is held.
    steepness: Vec<u8>,
    /// Per cell, whether its steepness is held where a spell put it, and
    /// is not worked out as it is set up (flag `0x4000000`).
    held: Vec<bool>,
    /// Per cell, which of its corner and the eight round it is lowest, as
    /// it was set up (the high four bits of `0x0e`). See [`Land::lowest`].
    lowest: Vec<u8>,
    /// The places where held cells are to cool, once they have waited
    /// (`0x969e9f`).
    cooling: Vec<Cooling>,
    /// The points whose height changed, to be set up again at the end of
    /// the turn (see [`Land::set_up_changed`]), or once the queue is full.
    changed: Vec<(i32, i32)>,
    /// The next setting up lifts no point (bit `0x80` of `0x89c661`).
    lifts_held: bool,
    revision: u64,
}

/// A place where held cells are to cool (`0x4509d0`): a block of cells,
/// its first given in half cells, or the cells of a shape.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cooling {
    /// How long it has waited (`0x00`), by sixteen turns at a time.
    age: u16,
    /// Waiting (1), cooling (2) or done (3) (`0x03`).
    stage: u8,
    /// The first cell, in half cells (`0x06`).
    from: (u8, u8),
    /// The cells it holds, in half cells: those of a block of so many
    /// across x and z (kind 2, `0x04` and `0x05`), or those a building's
    /// shape stood on (kind 1).
    cells: Vec<(u8, u8)>,
    /// How far round the land is set up again once they cool.
    reach: i32,
}

/// How long a place waits before its held cells cool (`0x5aa59c`), and
/// how many places there may be.
const COOLING_WAIT: u16 = 6000;
const MOST_COOLING: usize = 100;
/// The steepness below which a held cell no longer cools, but is let go.
const COOLED: u8 = 0x5c;

/// A quarter of a cell: the map is 256 of them across. Ground is judged
/// fit to walk on a quarter at a time, and ways across the land go from
/// one to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Quarter {
    pub x: u8,
    pub z: u8,
}

impl Quarter {
    pub const fn new(x: u8, z: u8) -> Self {
        Self { x, z }
    }

    /// The quarter a position is in.
    pub fn of(pos: WorldPos) -> Self {
        Self::new((pos.x >> 8) as u8, (pos.z >> 8) as u8)
    }

    /// The cell it is a quarter of.
    pub fn cell(self) -> (i32, i32) {
        ((self.x >> 1) as i32, (self.z >> 1) as i32)
    }

    /// The middle of the cell it is a quarter of.
    pub fn cell_middle(self) -> WorldPos {
        WorldPos::new(
            ((self.x & 0xfe) as u16 + 1) << 8,
            ((self.z & 0xfe) as u16 + 1) << 8,
        )
    }

    /// Whether another is a quarter of the same cell.
    pub fn shares_cell(self, other: Quarter) -> bool {
        self.cell() == other.cell()
    }
}

/// A building standing in a cell: what one who walks there needs to know
/// of it. The original marks such a cell with flag `0x200`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Built {
    pub building: ThingId,
    pub tribe: Option<Tribe>,
    /// It is still being built.
    pub under_way: bool,
}

/// Which buildings someone may go into, as a person's flags at `0x10`
/// in the original say. See "One step" in `docs/original-engine.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Entering {
    /// None: a building's cells stop it.
    #[default]
    No,
    /// The building it works on while that is being built, and any
    /// finished one of its tribe (bit 1).
    Building,
    /// A finished building that it works at (bit 2).
    Finished,
    /// The building that it works at (bit 4).
    Its,
    /// The building on whose cells what it goes for stands (bit
    /// `0x10000`, as one going for an enemy sets out, `0x439850`).
    Target,
}

/// What decides whether a walker may step into a building's cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pass {
    pub entering: Entering,
    pub tribe: Option<Tribe>,
    /// What it works at (`0x89` of a person): a building, or the shape of
    /// one being built.
    pub work: Option<ThingId>,
    /// The building that the shape it works on has begun, if any.
    pub work_building: Option<ThingId>,
    /// The building on whose cells what it goes for (`0x72`) stands.
    pub target_building: Option<ThingId>,
    /// It is getting out from among a building's cells, and no building
    /// stops it.
    pub among: bool,
}

impl Pass {
    /// For one who goes into no building.
    pub const NONE: Self = Self {
        entering: Entering::No,
        tribe: None,
        work: None,
        work_building: None,
        target_building: None,
        among: false,
    };

    /// For asking of the ground alone, as though no building stood on it.
    pub const ANY: Self = Self {
        among: true,
        ..Self::NONE
    };

    pub fn lets_in(&self, built: Built) -> bool {
        if self.among {
            return true;
        }
        match self.entering {
            Entering::No => false,
            Entering::Building if built.under_way => {
                self.work.is_none() || self.work_building == Some(built.building)
            }
            Entering::Building => built.tribe == self.tribe,
            Entering::Finished => !built.under_way && self.work == Some(built.building),
            Entering::Its => self.work == Some(built.building),
            Entering::Target => self.target_building == Some(built.building),
        }
    }
}

/// How steep the ground may be for one who looks for a way over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slope {
    /// What a way is first looked for over.
    Gentle,
    /// Anything that can be walked on at all.
    Any,
}

/// Where the original, starting a level, wipes a stretch of what it knows
/// of the gentle ground: this many quarters, counted along x from this
/// quarter on and on into the next rows.
const MISTAKEN_FROM: usize = 8 * 256 + 192;
const MISTAKEN: usize = 2048;

/// The bits of [`Land::fit`].
const FIT_ANY: u8 = 1;
const FIT_GENTLE: u8 = 2;
/// How many cells the original's loader sets up at a time.
const LOAD_BATCH: usize = 0x400;
/// How many quarters of cells there are.
const QUARTERS: usize = 4 * MAP_SIZE * MAP_SIZE;

impl Land {
    /// The land of a level, set up the way the original does it on loading,
    /// with every cell folded as its corners now stand.
    pub fn from_heights(heights: Vec<u16>) -> Self {
        let mut land = Self::as_loaded(heights);
        land.fold_again();
        land
    }

    /// The land of a level as the original's loader leaves it: some cells
    /// are still folded as they were before the points round them were
    /// lifted (see [`Land::set_up_as_loaded`]). The level's things are put
    /// on this land, and then it is folded again ([`Land::fold_again`]).
    pub fn as_loaded(heights: Vec<u16>) -> Self {
        assert_eq!(heights.len(), MAP_SIZE * MAP_SIZE);
        let mut land = Self {
            heights,
            folds: vec![false; MAP_SIZE * MAP_SIZE],
            shallows: vec![false; MAP_SIZE * MAP_SIZE],
            kinds: vec![[false; 4]; MAP_SIZE * MAP_SIZE],
            blocked: vec![false; MAP_SIZE * MAP_SIZE],
            built: vec![None; MAP_SIZE * MAP_SIZE],
            taken: vec![0; MAP_SIZE * MAP_SIZE],
            sites: vec![None; MAP_SIZE * MAP_SIZE],
            yards: vec![false; MAP_SIZE * MAP_SIZE],
            standing: vec![false; MAP_SIZE * MAP_SIZE],
            moved_under: vec![false; MAP_SIZE * MAP_SIZE],
            builders: vec![0; MAP_SIZE * MAP_SIZE],
            fit: vec![0; QUARTERS],
            steepness: vec![0; MAP_SIZE * MAP_SIZE],
            held: vec![false; MAP_SIZE * MAP_SIZE],
            lowest: vec![0; MAP_SIZE * MAP_SIZE],
            cooling: Vec::new(),
            changed: Vec::new(),
            lifts_held: false,
            revision: 1,
        };
        for z in 0..MAP_SIZE as i32 {
            for x in 0..MAP_SIZE as i32 {
                land.folds[index(x, z)] = land.fold_of(x, z);
                land.judge_slope(x, z);
            }
        }
        land.set_up_as_loaded();
        land.judge_all_shallows();
        land.judge_all_kinds();
        land.judge_all_footing();
        land
    }

    fn judge_all_kinds(&mut self) {
        for z in 0..MAP_SIZE as i32 {
            for x in 0..MAP_SIZE as i32 {
                self.kinds[index(x, z)] = self.corners_near_land(x, z);
            }
        }
    }

    fn judge_all_shallows(&mut self) {
        for z in 0..MAP_SIZE as i32 {
            for x in 0..MAP_SIZE as i32 {
                self.shallows[index(x, z)] = self.judge_shallows(x, z);
            }
        }
    }

    /// Land that is taken as it is, with the way each cell is folded given
    /// rather than worked out. For holding the original's land up to ours.
    pub fn from_parts(heights: Vec<u16>, folds: Vec<bool>) -> Self {
        assert_eq!(heights.len(), MAP_SIZE * MAP_SIZE);
        assert_eq!(folds.len(), MAP_SIZE * MAP_SIZE);
        let mut land = Self {
            heights,
            folds,
            shallows: vec![false; MAP_SIZE * MAP_SIZE],
            kinds: vec![[false; 4]; MAP_SIZE * MAP_SIZE],
            blocked: vec![false; MAP_SIZE * MAP_SIZE],
            built: vec![None; MAP_SIZE * MAP_SIZE],
            taken: vec![0; MAP_SIZE * MAP_SIZE],
            sites: vec![None; MAP_SIZE * MAP_SIZE],
            yards: vec![false; MAP_SIZE * MAP_SIZE],
            standing: vec![false; MAP_SIZE * MAP_SIZE],
            moved_under: vec![false; MAP_SIZE * MAP_SIZE],
            builders: vec![0; MAP_SIZE * MAP_SIZE],
            fit: vec![0; QUARTERS],
            steepness: vec![0; MAP_SIZE * MAP_SIZE],
            held: vec![false; MAP_SIZE * MAP_SIZE],
            lowest: vec![0; MAP_SIZE * MAP_SIZE],
            cooling: Vec::new(),
            changed: Vec::new(),
            lifts_held: false,
            revision: 1,
        };
        for z in 0..MAP_SIZE as i32 {
            for x in 0..MAP_SIZE as i32 {
                land.judge_slope(x, z);
            }
        }
        land.judge_all_shallows();
        land.judge_all_kinds();
        land.judge_all_footing();
        land
    }

    /// Judges every quarter of every cell fit to walk on or not, as a
    /// level is loaded (`0x422a60` over the whole map, from `0x484ccc`,
    /// once its buildings have set their ground), and wipes the stretch
    /// of the gentle map the original wipes.
    pub fn judge_all_footing(&mut self) {
        for qz in 0..2 * MAP_SIZE as i32 {
            for qx in 0..2 * MAP_SIZE as i32 {
                self.judge_footing(qx, qz);
            }
        }
        for fit in &mut self.fit[MISTAKEN_FROM..MISTAKEN_FROM + MISTAKEN] {
            *fit &= !FIT_GENTLE;
        }
    }

    /// Judges a quarter of a cell by its ground (`0x422bd0`), for either
    /// steepness.
    fn judge_footing(&mut self, qx: i32, qz: i32) {
        let at = Quarter {
            x: qx.rem_euclid(256) as u8,
            z: qz.rem_euclid(256) as u8,
        };
        let mut fit = 0;
        if self.ground_fit(at, Slope::Any) {
            fit |= FIT_ANY;
        }
        if self.ground_fit(at, Slope::Gentle) {
            fit |= FIT_GENTLE;
        }
        self.fit[at.z as usize * 256 + at.x as usize] = fit;
    }

    /// This land with other heights and folds, taken as they are. What
    /// was judged shallows, how steep each cell is and which way is
    /// lowest, stays as it was.
    pub fn reshaped(&self, heights: Vec<u16>, folds: Vec<bool>) -> Self {
        Self {
            steepness: self.steepness.clone(),
            held: self.held.clone(),
            lowest: self.lowest.clone(),
            cooling: self.cooling.clone(),
            shallows: self.shallows.clone(),
            blocked: self.blocked.clone(),
            built: self.built.clone(),
            taken: self.taken.clone(),
            sites: self.sites.clone(),
            standing: self.standing.clone(),
            moved_under: self.moved_under.clone(),
            builders: self.builders.clone(),
            fit: self.fit.clone(),
            ..Self::from_parts(heights, folds)
        }
    }

    /// Takes what another copy of the land has judged of the ground
    /// that can be walked on.
    pub fn footing_as(&mut self, other: &Land) {
        self.fit.clone_from(&other.fit);
    }

    /// Takes which cells another copy of the land has buildings stand
    /// on, and which have had their ground move under one.
    pub fn standing_as(&mut self, other: &Land) {
        self.standing.clone_from(&other.standing);
        self.moved_under.clone_from(&other.moved_under);
    }

    /// Takes which cells another copy of the land has nobody walk through.
    pub fn blocked_as(&mut self, other: &Land) {
        self.blocked.clone_from(&other.blocked);
    }

    /// Takes what another copy of the land has judged of the shallows.
    pub fn shallows_as(&mut self, other: &Land) {
        self.shallows.clone_from(&other.shallows);
    }

    /// Takes what another copy of the land has judged of how steep each
    /// cell is, which way is lowest from each, and what is held and is
    /// to cool.
    pub fn slopes_as(&mut self, other: &Land) {
        self.steepness.clone_from(&other.steepness);
        self.held.clone_from(&other.held);
        self.lowest.clone_from(&other.lowest);
        self.cooling.clone_from(&other.cooling);
    }

    /// Works out how steep a cell is, unless that is held, and which of
    /// its corner and the eight round it is lowest (in `0x44df40`): the
    /// corner, then those at z + 1, x + 1, z - 1, x - 1, x + 1 and z + 1,
    /// x + 1 and z - 1, x - 1 and z - 1, and x - 1 and z + 1; the first
    /// lowest.
    fn judge_slope(&mut self, x: i32, z: i32) {
        let around = [
            (0, 0),
            (0, 1),
            (1, 0),
            (0, -1),
            (-1, 0),
            (1, 1),
            (1, -1),
            (-1, -1),
            (-1, 1),
        ];
        let (mut highest, mut lowest, mut which) = (0, 0x401, 0);
        for (at, (dx, dz)) in around.into_iter().enumerate() {
            let height = self.height(x + dx, z + dz) as i16 as i32;
            highest = highest.max(height);
            if height < lowest {
                lowest = height;
                which = at as u8;
            }
        }
        let cell = index(x, z);
        self.lowest[cell] = which;
        if !self.held[cell] {
            self.steepness[cell] = if highest != 0 {
                ((highest - lowest) >> 3).clamp(1, 0x7f) as u8
            } else {
                0
            };
        }
    }

    /// How steep a cell is (`0x0a`), as worked out or as held.
    pub fn steepness(&self, cx: i32, cz: i32) -> u8 {
        self.steepness[index(cx, cz)]
    }

    /// Holds a cell's steepness where a spell puts it.
    pub fn hold_steepness(&mut self, cx: i32, cz: i32, steepness: u8) {
        self.steepness[index(cx, cz)] = steepness;
        self.held[index(cx, cz)] = true;
    }

    /// Whether a cell's steepness is held.
    pub fn is_held(&self, cx: i32, cz: i32) -> bool {
        self.held[index(cx, cz)]
    }

    /// Which of a cell's corner and the eight round it was lowest as it
    /// was last set up: 0 for its own, else 1 to 8 in the order of
    /// [`Land::judge_slope`]. See [`Land::lowest_way`].
    pub fn lowest(&self, cx: i32, cz: i32) -> u8 {
        self.lowest[index(cx, cz)]
    }

    /// The way to the lowest of a cell's corner and the eight round it,
    /// in cells, as [`Land::lowest`] gives it.
    pub fn lowest_way(which: u8) -> (i32, i32) {
        match which {
            1 => (0, 1),
            2 => (1, 0),
            3 => (0, -1),
            4 => (-1, 0),
            5 => (1, 1),
            6 => (1, -1),
            7 => (-1, -1),
            8 => (-1, 1),
            _ => (0, 0),
        }
    }

    /// Has the held cells of a block cool, once it has waited
    /// (`0x4509d0`, kind 2; the block's first cell in half cells). With
    /// the most there may be waiting, the one that has waited longest
    /// (the last of those) lets its cells go at once.
    pub fn cool_later(&mut self, from: (u8, u8), across: (u8, u8)) {
        let cells = (0..across.1)
            .flat_map(|row| {
                (0..across.0).map(move |column| {
                    (
                        from.0.wrapping_add(column * 2),
                        from.1.wrapping_add(row * 2),
                    )
                })
            })
            .collect();
        let reach = across.0.max(across.1) as i32 + 1;
        self.cool_cells_later(from, cells, reach);
    }

    /// The same for the cells a shape stood on (`0x4509d0`, kind 1): its
    /// first, in half cells, those of its cells in half cells, and how far
    /// round the land is set up again (from the shape's size).
    pub fn cool_cells_later(&mut self, from: (u8, u8), cells: Vec<(u8, u8)>, reach: i32) {
        if self.cooling.len() >= MOST_COOLING {
            let oldest = self
                .cooling
                .iter()
                .enumerate()
                .max_by_key(|(_, cooling)| cooling.age)
                .map(|(at, _)| at)
                .unwrap_or(0);
            let cooling = self.cooling.remove(oldest);
            self.cool(cooling, false);
        }
        self.cooling.push(Cooling {
            age: 0,
            stage: 1,
            from,
            cells,
            reach,
        });
    }

    /// Every sixteenth turn, at its end (`0x450a70`): each place has
    /// waited sixteen turns more, and once it has waited long enough its
    /// held cells cool; once none of them did, it is done with.
    pub fn cool_held(&mut self, turn: u32) {
        if turn & 0xf != 0 || self.cooling.is_empty() {
            return;
        }
        let mut done = false;
        for at in 0..self.cooling.len() {
            let cooling = &mut self.cooling[at];
            cooling.age = cooling.age.wrapping_add(16);
            match cooling.stage {
                1 if cooling.age >= COOLING_WAIT => cooling.stage = 2,
                2 => {
                    let cooling = cooling.clone();
                    if self.cool(cooling, true) {
                        self.cooling[at].stage = 3;
                        done = true;
                    }
                }
                _ => {}
            }
        }
        if done {
            self.cooling.retain(|cooling| cooling.stage != 3);
        }
    }

    /// The held cells of a block cool by 2 (`0x450b30`), and are let go
    /// once they are below `0x5c`; or, not cooling, are all let go. The
    /// land round is set up again. Whether none cooled.
    fn cool(&mut self, cooling: Cooling, cooled: bool) -> bool {
        let mut none = true;
        let (x0, z0) = cooling.from;
        for &(hx, hz) in &cooling.cells {
            let cell = index((hx >> 1) as i32, (hz >> 1) as i32);
            if !cooled {
                self.held[cell] = false;
            } else if self.steepness[cell] >= COOLED && self.held[cell] {
                none = false;
                self.steepness[cell] -= 2;
                if self.steepness[cell] <= COOLED {
                    self.held[cell] = false;
                }
            }
        }
        let reach = cooling.reach;
        self.set_up_later((x0 >> 1) as i32 + reach, (z0 >> 1) as i32 + reach, reach);
        none
    }

    /// Says whether something stands in a cell that nobody walks through.
    pub fn set_blocked(&mut self, cx: i32, cz: i32, blocked: bool) {
        if self.blocked[index(cx, cz)] != blocked {
            self.blocked[index(cx, cz)] = blocked;
            // As flag `0x80000` changes (`0x44fad0`), the quarters two
            // either side of the cell's middle are judged afresh.
            self.look_again_round_quarter(2 * cx + 1, 2 * cz + 1, 1);
            self.revision += 1;
        }
    }

    /// Says which building stands in a cell, if any. It also takes the
    /// cell (see [`Land::take`]).
    pub fn set_built(&mut self, cx: i32, cz: i32, built: Option<Built>) {
        if let Some(built) = built {
            self.take(cx, cz, Some(built.building));
        }
        if self.built[index(cx, cz)] != built {
            self.built[index(cx, cz)] = built;
            self.revision += 1;
        }
    }

    /// The building that stands in a cell.
    pub fn built(&self, cx: i32, cz: i32) -> Option<Built> {
        self.built[index(cx, cz)]
    }

    /// Gives a cell to a building or to the shape of one being built, or
    /// frees it.
    pub fn take(&mut self, cx: i32, cz: i32, by: Option<ThingId>) {
        self.taken[index(cx, cz)] = by.map_or(0, |by| by.0 as u16);
    }

    /// The building, or the shape of one, that has taken a cell.
    pub fn taken_by(&self, cx: i32, cz: i32) -> Option<ThingId> {
        match self.taken[index(cx, cz)] {
            0 => None,
            slot => Some(ThingId(slot as u32)),
        }
    }

    /// Marks a cell as about a tribe's reincarnation site, or as about
    /// none.
    pub fn mark_site(&mut self, cx: i32, cz: i32, tribe: Option<Tribe>) {
        self.sites[index(cx, cz)] = tribe;
    }

    /// The tribe whose reincarnation site a cell is about.
    pub fn site(&self, cx: i32, cz: i32) -> Option<Tribe> {
        self.sites[index(cx, cz)]
    }

    /// Frees every cell that a building or a shape has taken, and has
    /// no building stand anywhere.
    pub fn free_all(&mut self) {
        self.taken.fill(0);
        self.built.fill(None);
        self.yards.fill(false);
    }

    /// Marks a cell as the yard of a shape, or as no longer one. A shape
    /// marks its yard when it is made, and frees it when it goes, whether
    /// or not another shape has its yard there too.
    pub fn mark_yard(&mut self, cx: i32, cz: i32, yard: bool) {
        self.yards[index(cx, cz)] = yard;
    }

    /// Whether a cell is the yard of a shape.
    pub fn is_yard(&self, cx: i32, cz: i32) -> bool {
        self.yards[index(cx, cz)]
    }

    /// Marks a cell as one a building stands on, or as no longer one.
    pub fn mark_standing(&mut self, cx: i32, cz: i32, standing: bool) {
        self.standing[index(cx, cz)] = standing;
    }

    /// Whether a building stands on a cell as its own.
    pub fn standing(&self, cx: i32, cz: i32) -> bool {
        self.standing[index(cx, cz)]
    }

    /// Marks a cell as one whose ground has moved under the building
    /// there, or as no longer one.
    pub fn mark_moved_under(&mut self, cx: i32, cz: i32, moved: bool) {
        self.moved_under[index(cx, cz)] = moved;
    }

    /// Whether the ground has moved under the building in a cell since it
    /// last saw to it.
    pub fn moved_under(&self, cx: i32, cz: i32) -> bool {
        self.moved_under[index(cx, cz)]
    }

    /// The tribes that may build on each cell, row by row along x.
    pub fn all_builders(&self) -> &[u8] {
        &self.builders
    }

    /// Takes which tribes may build on each cell, row by row along x.
    pub fn set_builders(&mut self, builders: &[u8]) {
        self.builders.copy_from_slice(builders);
    }

    /// The tribes that may build on a cell, a bit each by number.
    pub fn builders(&self, cx: i32, cz: i32) -> u8 {
        self.builders[index(cx, cz)]
    }

    /// Lets a tribe build on a cell, or no longer.
    pub fn mark_builder(&mut self, cx: i32, cz: i32, tribe: Tribe, may: bool) {
        let bit = 1 << tribe.index();
        let builders = &mut self.builders[index(cx, cz)];
        if may {
            *builders |= bit;
        } else {
            *builders &= !bit;
        }
    }

    /// Has the ground judged afresh in the square of quarters `2 * reach`
    /// either side of a grid point's (`0x422a60`, as a jolt has it).
    pub fn look_again_round(&mut self, x: i32, z: i32, reach: i32) {
        self.look_again_round_quarter(2 * x, 2 * z, reach);
    }

    /// The same about a quarter of a cell.
    fn look_again_round_quarter(&mut self, qx: i32, qz: i32, reach: i32) {
        for qz in qz - 2 * reach..=qz + 2 * reach {
            for qx in qx - 2 * reach..=qx + 2 * reach {
                self.judge_footing(qx, qz);
            }
        }
    }

    /// Whether a cell is folded along the line between its x+1 and its z+1
    /// corner.
    pub fn fold(&self, cx: i32, cz: i32) -> bool {
        self.folds[index(cx, cz)]
    }

    /// A square of four grid points is two triangles, and which two is
    /// decided by the corner that is furthest from the average height: it
    /// gets a triangle of its own.
    fn fold_of(&self, x: i32, z: i32) -> bool {
        let corners = [
            self.height(x, z) as i32,
            self.height(x, z + 1) as i32,
            self.height(x + 1, z) as i32,
            self.height(x + 1, z + 1) as i32,
        ];
        let average = corners.iter().sum::<i32>() >> 2;
        let apart = corners.map(|height| (average - height).abs());
        let most = apart.into_iter().max().unwrap_or(0);
        apart[0] == most || apart[3] == most
    }

    /// Points at sea level that are surrounded by land are not sea: the
    /// original lifts them one step, which is what keeps a hollow from
    /// being taken for water. Its loader sets the whole map up twice
    /// (`0x484cc0`, `0x44ddf0` going over it again), in batches of `0x400`
    /// cells a row at a time from cell 64,64, over 129 rows of 129 so that
    /// the first row and column come round again (`0x44df40`). A batch
    /// first folds its cells and notes which have land at one of the nine
    /// points round them, and only then lifts its points: a cell is folded
    /// before the points of its batch are lifted. A point is lifted when the
    /// four cells it is a corner of are inland, and a cell is inland when
    /// its four corners' cells have land near; a cell not set up yet counts
    /// as inland.
    fn set_up_as_loaded(&mut self) {
        let side = MAP_SIZE as i32 + 1;
        let mut near_land = vec![false; MAP_SIZE * MAP_SIZE];
        // A cell not yet set up is of kind 0, which is land.
        let mut inland = vec![true; MAP_SIZE * MAP_SIZE];
        let mut batched = vec![false; MAP_SIZE * MAP_SIZE];
        let mut batch = Vec::with_capacity(LOAD_BATCH);
        for _ in 0..2 {
            for z in 0..side {
                for x in 0..side {
                    let (x, z) = ((x + 64) & 127, (z + 64) & 127);
                    if std::mem::replace(&mut batched[index(x, z)], true) {
                        continue;
                    }
                    batch.push((x, z));
                    if batch.len() == LOAD_BATCH {
                        self.set_up_batch(&mut batch, &mut near_land, &mut inland);
                        batched.fill(false);
                    }
                }
            }
            self.set_up_batch(&mut batch, &mut near_land, &mut inland);
            batched.fill(false);
        }
    }

    fn set_up_batch(
        &mut self,
        batch: &mut Vec<(i32, i32)>,
        near_land: &mut [bool],
        inland: &mut [bool],
    ) {
        let around =
            |x: i32, z: i32| (-1..=1).flat_map(move |dz| (-1..=1).map(move |dx| (x + dx, z + dz)));
        for &(x, z) in batch.iter() {
            self.folds[index(x, z)] = self.fold_of(x, z);
            near_land[index(x, z)] = around(x, z).any(|(x, z)| self.height(x, z) != 0);
        }
        for &(x, z) in batch.iter() {
            inland[index(x, z)] = [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)]
                .iter()
                .all(|&(x, z)| near_land[index(x, z)]);
        }
        for &(x, z) in batch.iter() {
            if self.height(x, z) == 0
                && [(x, z), (x, z - 1), (x - 1, z - 1), (x - 1, z)]
                    .iter()
                    .all(|&(x, z)| inland[index(x, z)])
            {
                self.heights[index(x, z)] = 1;
            }
        }
        batch.clear();
    }

    /// Folds every cell as its corners stand.
    pub fn fold_again(&mut self) {
        for z in 0..MAP_SIZE as i32 {
            for x in 0..MAP_SIZE as i32 {
                self.folds[index(x, z)] = self.fold_of(x, z);
            }
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Raw grid, row-major: `z * MAP_SIZE + x`.
    pub fn heights(&self) -> &[u16] {
        &self.heights
    }

    /// Height of a grid point; coordinates wrap.
    pub fn height(&self, x: i32, z: i32) -> u16 {
        self.heights[index(x, z)]
    }

    pub fn set_height(&mut self, x: i32, z: i32, height: u16) {
        self.put_height(x, z, height);
        self.set_up_later(x, z, 1);
    }

    /// Puts a height straight in, as the original does in its erosion:
    /// the cells round keep their folds until the point is set up.
    pub fn write_height(&mut self, x: i32, z: i32, height: u16) {
        self.heights[index(x, z)] = height;
        self.revision += 1;
    }

    /// Queues the points within `reach` of a grid point for
    /// [`Land::set_up_changed`] (`0x44ddf0`).
    pub fn set_up_later(&mut self, x: i32, z: i32, reach: i32) {
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                let point = (
                    (x + dx).rem_euclid(MAP_SIZE as i32),
                    (z + dz).rem_euclid(MAP_SIZE as i32),
                );
                if self.changed.contains(&point) {
                    continue;
                }
                self.changed.push(point);
                // The queue holds `0x400`: full, it is set up there and
                // then, whatever is still to change.
                if self.changed.len() == LOAD_BATCH {
                    let held = self.lifts_held;
                    self.set_up();
                    self.lifts_held = held;
                }
            }
        }
    }

    /// What the original does for the points whose height changed, and
    /// those near them (`0x44df40`): as at load, a point left at sea
    /// level with land all round is lifted a step. All are judged before
    /// any is lifted. It is done at the end of a turn, or at once for a
    /// corner that is dug.
    pub fn set_up_changed(&mut self) {
        self.set_up();
    }

    /// Sets the points within `reach` of a grid point up at once.
    pub fn set_up_around(&mut self, x: i32, z: i32, reach: i32) {
        self.set_up_later(x, z, reach);
        self.set_up();
    }

    /// Has the next setting up, whenever that comes, lift no point.
    pub fn hold_lifts(&mut self) {
        self.lifts_held = true;
    }

    fn set_up(&mut self) {
        let lift = !std::mem::take(&mut self.lifts_held);
        let mut queued = std::mem::take(&mut self.changed);
        queued.sort_unstable();
        // Each queued point's cell is folded anew, before any lift; the
        // cells round a point that is lifted keep their folds.
        for &(x, z) in &queued {
            self.folds[index(x, z)] = self.fold_of(x, z);
            self.judge_slope(x, z);
        }
        // Whether a cell is shallows rests on the points from one before
        // its corner to two after.
        let mut judged: Vec<(i32, i32)> = queued
            .iter()
            .flat_map(|&(x, z)| {
                (-1..=2).flat_map(move |dz| (-1..=2).map(move |dx| (x - dx, z - dz)))
            })
            .map(|(x, z)| (x.rem_euclid(MAP_SIZE as i32), z.rem_euclid(MAP_SIZE as i32)))
            .collect();
        judged.sort_unstable();
        judged.dedup();
        for &(x, z) in &judged {
            self.shallows[index(x, z)] = self.judge_shallows(x, z);
        }
        // A cell's kind is judged anew only if its own point is queued.
        for &(x, z) in &queued {
            self.kinds[index(x, z)] = self.corners_near_land(x, z);
        }
        if lift {
            self.lift(queued);
        }
    }

    /// Lifts the queued points left at sea level with land all round.
    fn lift(&mut self, queued: Vec<(i32, i32)>) {
        let lifted: Vec<(i32, i32)> = queued
            .into_iter()
            .filter(|&(x, z)| self.height(x, z) == 0 && self.inland(x, z))
            .collect();
        for (x, z) in lifted {
            self.heights[index(x, z)] = 1;
            self.revision += 1;
        }
    }

    /// A corner dug by a builder (`0x44fde0`): brought nearer `target` by
    /// `step` at most, and the land within two set up at once. Whether it
    /// changed, and whether it reached the target (before any lift).
    pub fn dig(&mut self, x: i32, z: i32, target: i16, step: i16) -> (bool, bool) {
        self.dig_and(x, z, target, step, true)
    }

    /// The same dig with the land not set up at all.
    pub fn dig_alone(&mut self, x: i32, z: i32, target: i16, step: i16) -> (bool, bool) {
        self.dig_and(x, z, target, step, false)
    }

    fn dig_and(&mut self, x: i32, z: i32, target: i16, step: i16, set_up: bool) -> (bool, bool) {
        let now = self.height(x, z) as i16;
        if now == target {
            return (false, true);
        }
        let next = if (now - target).abs() <= step {
            target
        } else if now < target {
            now + step
        } else {
            now - step
        };
        // The cells round it are folded as the land is set up, or not
        // at all.
        self.heights[index(x, z)] = next as u16;
        self.revision += 1;
        if set_up {
            self.set_up_later(x, z, 2);
            self.set_up();
        }
        (true, next == target)
    }

    fn put_height(&mut self, x: i32, z: i32, height: u16) {
        self.heights[index(x, z)] = height;
        for (cx, cz) in [(x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z)] {
            self.folds[index(cx, cz)] = self.fold_of(cx, cz);
        }
        self.revision += 1;
    }

    /// Whether the four cells round a grid point are all land, as they
    /// were last judged.
    fn inland(&self, x: i32, z: i32) -> bool {
        [(x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z)]
            .iter()
            .all(|&(cx, cz)| self.is_all_land(cx, cz))
    }

    /// Ground height under a position, as the original works it out: on the
    /// triangle of the cell that the position is over, in steps of two
    /// units, rounding each slope down. That rounding can put a spot on
    /// nearly flat ground a step below sea level.
    pub fn height_at(&self, pos: WorldPos) -> i16 {
        let (cx, cz) = ((pos.x >> 9) as i32, (pos.z >> 9) as i32);
        let (fx, fz) = (((pos.x & 0x1fe) >> 1) as i32, ((pos.z & 0x1fe) >> 1) as i32);
        let h00 = self.height(cx, cz) as i32;
        let h10 = self.height(cx + 1, cz) as i32;
        let h01 = self.height(cx, cz + 1) as i32;
        let h11 = self.height(cx + 1, cz + 1) as i32;
        let along = |rise: i32, part: i32| (rise * part) >> 8;
        let height = if self.folds[index(cx, cz)] {
            if fx + fz >= 256 {
                h11 + along(h10 - h11, 256 - fz) + along(h01 - h11, 256 - fx)
            } else {
                h00 + along(h10 - h00, fx) + along(h01 - h00, fz)
            }
        } else if fx <= fz {
            h00 + along(h11 - h01, fx) + along(h01 - h00, fz)
        } else {
            h00 + along(h11 - h10, fz) + along(h10 - h00, fx)
        };
        height as i16
    }

    /// How uneven the ground is under a position: how far the highest
    /// corner of its triangle is above the lowest (`0x44f750`), counting
    /// heights from 0 to `0x400`.
    pub fn unevenness_at(&self, pos: WorldPos) -> i32 {
        let (cx, cz) = ((pos.x >> 9) as i32, (pos.z >> 9) as i32);
        let (fx, fz) = (((pos.x & 0x1fe) >> 1) as i32, ((pos.z & 0x1fe) >> 1) as i32);
        let h00 = self.height(cx, cz) as i16 as i32;
        let h10 = self.height(cx + 1, cz) as i16 as i32;
        let h01 = self.height(cx, cz + 1) as i16 as i32;
        let h11 = self.height(cx + 1, cz + 1) as i16 as i32;
        let corners = if self.folds[index(cx, cz)] {
            if fx + fz >= 0x100 {
                [h01, h11, h10]
            } else {
                [h00, h01, h10]
            }
        } else if fx <= fz {
            [h00, h01, h11]
        } else {
            [h00, h11, h10]
        };
        let lowest = corners.iter().fold(0x400, |low, &h| low.min(h));
        let highest = corners.iter().fold(0, |high, &h| high.max(h));
        highest - lowest
    }

    /// Which way the ground falls under a position, along x and along z:
    /// how much higher the near side of its triangle is than the far
    /// side, three eighths of it (`0x4ebd10`).
    pub fn slope_at(&self, pos: WorldPos) -> (i32, i32) {
        let (cx, cz) = ((pos.x >> 9) as i32, (pos.z >> 9) as i32);
        let (fx, fz) = (((pos.x & 0x1fe) >> 1) as i32, ((pos.z & 0x1fe) >> 1) as i32);
        let h00 = self.height(cx, cz) as i32;
        let h10 = self.height(cx + 1, cz) as i32;
        let h01 = self.height(cx, cz + 1) as i32;
        let h11 = self.height(cx + 1, cz + 1) as i32;
        let (x, z) = if self.folds[index(cx, cz)] {
            if fx + fz <= 0xff {
                (h00 - h10, h00 - h01)
            } else {
                (h01 - h11, h10 - h11)
            }
        } else if fx <= fz {
            (h01 - h11, h00 - h01)
        } else {
            (h00 - h10, h10 - h11)
        };
        let part = |fall: i32| (fall as i16 as i32 * 3) >> 3;
        (part(x), part(z))
    }

    /// Whether a grid point is near land: it or one of the eight around
    /// it is above the sea, or it was left pinned steep (see
    /// [`Land::hold_steepness`]).
    fn near_land(&self, x: i32, z: i32) -> bool {
        (-1..=1).any(|dz| (-1..=1).any(|dx| self.height(x + dx, z + dz) != 0))
            || self.is_held(x, z) && self.steepness(x, z) != 0
    }

    /// [`Land::near_land`] of a cell's corners, going round: its own, the
    /// one at z+1, the one opposite and the one at x+1.
    fn corners_near_land(&self, cx: i32, cz: i32) -> [bool; 4] {
        [
            self.near_land(cx, cz),
            self.near_land(cx, cz + 1),
            self.near_land(cx + 1, cz + 1),
            self.near_land(cx + 1, cz),
        ]
    }

    /// Whether a cell was land all over, every corner near land, when it
    /// was last set up: a height written straight in counts only from the
    /// end of the turn.
    pub fn is_all_land(&self, cx: i32, cz: i32) -> bool {
        self.kinds[index(cx, cz)] == [true; 4]
    }

    /// Whether a cell was sea all over, no corner near land, when it was
    /// last set up (flag 2 of its kind's row at `0x5aa328`).
    pub fn is_set_up_sea(&self, cx: i32, cz: i32) -> bool {
        self.kinds[index(cx, cz)] == [false; 4]
    }

    /// How many corners of a cell were near land when it was last set
    /// up.
    pub fn land_corners(&self, cx: i32, cz: i32) -> usize {
        self.kinds[index(cx, cz)]
            .iter()
            .filter(|&&near| near)
            .count()
    }

    /// How far the highest corner of a cell is above the lowest.
    pub fn spread(&self, cx: i32, cz: i32) -> i32 {
        let corners = [
            self.height(cx, cz),
            self.height(cx + 1, cz),
            self.height(cx, cz + 1),
            self.height(cx + 1, cz + 1),
        ];
        (corners.iter().max().unwrap() - corners.iter().min().unwrap()) as i32
    }

    /// Whether a cell is part land and part sea: some of its corners are
    /// near land and some are not (flags `0x3c` of its kind's row at
    /// `0x5aa328`), two opposite ones among them.
    pub fn is_shore(&self, cx: i32, cz: i32) -> bool {
        let near = self.corners_near_land(cx, cz);
        let count = near.iter().filter(|&&near| near).count();
        !matches!(count, 0 | 4)
    }

    /// How the water lies in a shore cell: which way it is from the land
    /// and where in the cell one goes to stand in it. `None` for cells
    /// that are all land or all sea.
    pub fn shore(&self, cx: i32, cz: i32) -> Option<Shore> {
        Self::shore_of(self.corners_near_land(cx, cz), cx, cz)
    }

    /// [`Land::shore`] of a cell as it was when last set up (`0x465580`).
    pub fn set_up_shore(&self, cx: i32, cz: i32) -> Option<Shore> {
        Self::shore_of(self.kinds[index(cx, cz)], cx, cz)
    }

    fn shore_of(near: [bool; 4], cx: i32, cz: i32) -> Option<Shore> {
        // Angles in eighths of a turn, places in eighths of a cell.
        let (towards_water, spots) = match near {
            [false, false, false, false] | [true, true, true, true] => return None,
            // Land along one side.
            [false, true, true, false] => (4, Some([(2, 1), (6, 1)])),
            [false, false, true, true] => (6, Some([(6, 1), (6, 30)])),
            [true, false, false, true] => (0, Some([(2, 30), (6, 30)])),
            [true, true, false, false] => (2, Some([(1, 3), (1, 30)])),
            // Land at one corner.
            [false, false, true, false] => (5, Some([(6, 1), (6, 1)])),
            [false, false, false, true] => (7, Some([(6, 30), (6, 30)])),
            [true, false, false, false] => (1, Some([(1, 30), (1, 30)])),
            [false, true, false, false] => (3, Some([(1, 1), (1, 1)])),
            // Land at three corners.
            [true, true, false, true] => (1, Some([(1, 4), (5, 30)])),
            [true, true, true, false] => (3, Some([(3, 1), (1, 29)])),
            [false, true, true, true] => (5, Some([(2, 1), (6, 29)])),
            [true, false, true, true] => (7, Some([(6, 28), (3, 30)])),
            // Land at two opposite corners.
            [true, false, true, false] => (1, None),
            [false, true, false, true] => (3, None),
        };
        Some(Shore {
            towards_water: towards_water * (crate::FULL_TURN / 8),
            spots: spots.map(|spots| {
                spots.map(|(x, z): (u16, u16)| {
                    WorldPos::new(
                        ((cx as u16) << 9).wrapping_add(x << 6),
                        ((cz as u16) << 9).wrapping_add(z << 6),
                    )
                })
            }),
        })
    }

    /// Whether there is ground to stand on at a position. Inland there is.
    /// On the shore the ground is a strip a quarter of a cell wide along
    /// each side that has land at both ends, or just the corner if only one
    /// corner has land; the rest of the cell is sea, whatever its height.
    pub fn is_ground(&self, pos: WorldPos) -> bool {
        Self::ground_of(
            self.corners_near_land((pos.x >> 9) as i32, (pos.z >> 9) as i32),
            pos,
        )
    }

    /// [`Land::is_ground`] by the cell as it was when last set up
    /// (`0x44f980`).
    pub fn is_set_up_ground(&self, pos: WorldPos) -> bool {
        Self::ground_of(
            self.kinds[index((pos.x >> 9) as i32, (pos.z >> 9) as i32)],
            pos,
        )
    }

    fn ground_of(near: [bool; 4], pos: WorldPos) -> bool {
        // Where in the cell, in eighths.
        let (x, z) = ((pos.x >> 6) & 7, (pos.z >> 6) & 7);
        let (low_x, high_x, low_z, high_z) = (x < 2, x >= 6, z < 2, z >= 6);
        match near {
            [true, true, true, true] => true,
            [true, false, false, false] => low_x && low_z,
            [false, true, false, false] => low_x && high_z,
            [false, false, true, false] => high_x && high_z,
            [false, false, false, true] => high_x && low_z,
            // Land at two opposite corners (kinds 14 and 15 of the
            // table at `0x5aa328`). Each is ground along three quarters
            // of its high x, the first all but the quarter at low z and
            // the second all but that at high z.
            [true, false, true, false] => (low_x && low_z) || (high_x && !low_z),
            [false, true, false, true] => (low_x && high_z) || (high_x && !high_z),
            [own, far_z, opposite, far_x] => {
                (own && far_z && low_x)
                    || (far_z && opposite && high_z)
                    || (opposite && far_x && high_x)
                    || (far_x && own && low_z)
            }
        }
    }

    /// Whether a cell was a shore cell lying flat in the water, with
    /// nothing high and no building next to it, when it was last set up.
    pub fn is_shallows(&self, cx: i32, cz: i32) -> bool {
        self.shallows[index(cx, cz)]
    }

    /// Has a cell no longer count as shallows, until it is set up again.
    pub fn clear_shallows(&mut self, cx: i32, cz: i32) {
        self.shallows[index(cx, cz)] = false;
    }

    /// Whether a shore cell lies flat in the water with nothing high and
    /// no building next to it (`0x44e2cf`).
    fn judge_shallows(&self, cx: i32, cz: i32) -> bool {
        const HIGH: u16 = 336;
        let around = (-1..=2).flat_map(|dz| (-1..=2).map(move |dx| (dx, dz)));
        let next_to = (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz)));
        self.is_shore(cx, cz)
            && around.clone().all(|(dx, dz)| {
                let height = self.height(cx + dx, cz + dz);
                let corner = (0..=1).contains(&dx) && (0..=1).contains(&dz);
                if corner { height == 0 } else { height <= HIGH }
            })
            && next_to
                .filter(|&step| step != (0, 0))
                .all(|(dx, dz)| self.built(cx + dx, cz + dz).is_none())
    }

    /// Whether the ground at a position is too steep to walk on, or taken
    /// up by a building one may not go into.
    pub fn is_too_steep(&self, pos: WorldPos, pass: Pass) -> bool {
        !self.footing_for(Quarter::of(pos), Slope::Any, pass)
    }

    /// Whether something in the air bounces off a cell (`0x4e9be0`): what
    /// stands there that nobody walks through, or a building it may not go
    /// into, whether or not it is among a building's cells.
    pub fn bounces_off(&self, cx: i32, cz: i32, pass: Pass) -> bool {
        let pass = Pass {
            among: false,
            ..pass
        };
        self.blocked[index(cx, cz)]
            || self.built[index(cx, cz)].is_some_and(|built| !pass.lets_in(built))
    }

    /// Whether a quarter of a cell is fit to walk on: nothing stands in the
    /// cell that nobody walks through, and the ground is not too steep. A
    /// cell's steepness is judged in quarters: by the triangle the quarter
    /// lies in, or by all four corners if the fold runs through it.
    ///
    /// The original keeps the answers, for either steepness, and starting
    /// a level it wipes a stretch of those for the gentle one by mistake.
    /// There the gentle ground counts as unfit until the land changes.
    pub fn footing(&self, at: Quarter, slope: Slope) -> bool {
        self.footing_for(at, slope, Pass::NONE)
    }

    /// The same, for one who may go into some buildings.
    pub fn footing_for(&self, at: Quarter, slope: Slope, pass: Pass) -> bool {
        let (cx, cz) = at.cell();
        if self.blocked[index(cx, cz)]
            || self.built[index(cx, cz)].is_some_and(|built| !pass.lets_in(built))
        {
            return false;
        }
        let bit = match slope {
            Slope::Gentle => FIT_GENTLE,
            Slope::Any => FIT_ANY,
        };
        self.fit[at.z as usize * 256 + at.x as usize] & bit != 0
    }

    /// Whether the ground of a quarter is gentle enough, by the heights
    /// as they are now: by the three corners of the triangle the quarter
    /// lies in, or by all four if the fold runs through it.
    fn ground_fit(&self, at: Quarter, slope: Slope) -> bool {
        let (cx, cz) = at.cell();
        let steepest = match slope {
            Slope::Gentle => 210,
            Slope::Any => 384,
        };
        let (far_x, far_z) = (at.x & 1 != 0, at.z & 1 != 0);
        let h00 = self.height(cx, cz) as i32;
        let h10 = self.height(cx + 1, cz) as i32;
        let h01 = self.height(cx, cz + 1) as i32;
        let h11 = self.height(cx + 1, cz + 1) as i32;
        let all = [h00, h10, h01, h11];
        let corners: &[i32] = match (self.folds[index(cx, cz)], far_x, far_z) {
            (true, false, false) => &[h00, h01, h10],
            (true, true, true) => &[h01, h11, h10],
            (false, false, true) => &[h00, h01, h11],
            (false, true, false) => &[h00, h11, h10],
            _ => &all,
        };
        let highest = corners.iter().copied().max().unwrap_or(0).max(0);
        let lowest = corners.iter().copied().min().unwrap_or(0).min(0x400);
        highest - lowest <= steepest
    }

    /// Whether a cell is sea all over: no corner is near land.
    pub fn is_sea(&self, cx: i32, cz: i32) -> bool {
        self.corners_near_land(cx, cz) == [false; 4]
    }

    /// Whether all four corners of a cell are at sea level.
    pub fn is_water_cell(&self, cx: i32, cz: i32) -> bool {
        self.height(cx, cz) == 0
            && self.height(cx + 1, cz) == 0
            && self.height(cx, cz + 1) == 0
            && self.height(cx + 1, cz + 1) == 0
    }

    pub fn max_height(&self) -> u16 {
        self.heights.iter().copied().max().unwrap_or(0)
    }
}

/// How the water lies in a shore cell. See [`Land::shore`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shore {
    /// The direction from the land out over the water.
    pub towards_water: i32,
    /// The two places where one stands in the water here. Some lie
    /// cells away along z, in the original too: it looks as if a small
    /// step back was meant and read as a large step forward.
    pub spots: Option<[WorldPos; 2]>,
}

/// Where a grid point or cell is in the row-major grids; coordinates wrap.
fn index(x: i32, z: i32) -> usize {
    let x = x.rem_euclid(MAP_SIZE as i32) as usize;
    let z = z.rem_euclid(MAP_SIZE as i32) as usize;
    z * MAP_SIZE + x
}
