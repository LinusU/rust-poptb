//! The computer players' scripts (`0x48c6b0`), run for each computer
//! player every turn. A script is a list of tokens: blocks of statements,
//! conditions and commands, each operand the index of a value in the
//! script's table. See "The computer players' scripts" in
//! `docs/original-engine.md`.

use pop_world::Told;
use pop_world::computer::{BEGIN, END, END_OF_SCRIPT, MarkerEntry, SpellEntry, flags};
use pop_world::thing::effect;
use pop_world::{BuildingKind, Effect, Order, Show, ThingClass, Tribe, World, WorldPos};

use crate::census;

/// The turns a glow told to go still fades for (`0x50d150`).
const GLOW_FADES: i16 = 0x10;
/// The effect model of a fire a script lights for show.
const FLAME: u8 = 85;

/// The statements.
const IF: u16 = 1000;
const ELSE: u16 = 0x3e9;
const EVERY: u16 = 0x3ed;
const DO: u16 = 0x3ee;
const SET: u16 = 0x3ef;
const INCREASE: u16 = 0x3f0;
const DECREASE: u16 = 0x3f1;
const MULTIPLY: u16 = 0x401;
const DIVIDE: u16 = 0x402;

/// The conditions.
const GREATER: u16 = 0x3f4;
const LESS: u16 = 0x3f5;
const EQUAL: u16 = 0x3f6;
const NOT_EQUAL: u16 = 0x3f7;
const AT_LEAST: u16 = 0x3f8;
const AT_MOST: u16 = 0x3f9;
const AND: u16 = 0x3fc;
const OR: u16 = 0x3fd;

/// The operands that switch something.
/// What command `0x5e` finds (`0x491db0`, `0x4f2c70`): the place of a
/// marker, or of a tribe's building or shaman as an attack looks for it;
/// with that, whether one of the player's people, picked as a task picks
/// one with flags 7 near the middle of its land, finds a way from the
/// middle of its cell to the middle of the place's (or of the first cell
/// free to rest in about it, `0x4f5d30`). 1 if so, 0 if not, -1 with no
/// thing or nobody. The place is kept for the next attack if asked and
/// the way was found.
fn reachable(world: &mut World, tribe: Tribe, whose: i32, what: u8, which: i32, keep: bool) -> i32 {
    let computer = &mut world.tribes[tribe.index()].computer;
    computer.target = None;
    let (at, thing) = if what == 0 {
        (crate::tasks::marker(world, which as i16), 0)
    } else {
        let found = Tribe::ALL
            .get(whose as usize)
            .and_then(|&whose| crate::to_war::find(world, whose, what, which));
        let Some(found) = found else {
            return -1;
        };
        let Some(at) = crate::to_war::place_of(world, found) else {
            return -1;
        };
        (at, found.0 as u16)
    };
    let to = crate::to_wild::free_near(world, at).unwrap_or(at);
    let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
    let Some(walker) = crate::tasks::pick_one(world, tribe, None, None, middle, 7) else {
        return -1;
    };
    let Some(mut walker) = world.things.get(walker).cloned() else {
        return -1;
    };
    let (from, to) = (crate::tasks::middle_of(middle), crate::tasks::middle_of(to));
    let found = crate::routes::try_way_from(world, &mut walker, from, to);
    world.things.put_back(walker);
    if found && keep {
        world.tribes[tribe.index()].computer.target = Some((at, thing));
    }
    found as i32
}

/// Sets a byte of the spells a computer player's shaman may cast, as
/// they lie in the original's record from `0x4c6`, `0xc` bytes each.
fn set_spell_byte(spells: &mut [SpellEntry], at: usize, byte: u8) {
    let Some(entry) = spells.get_mut(at / 0xc) else {
        return;
    };
    match at % 0xc {
        at @ 0..=3 => {
            let mut keep = entry.keep.to_le_bytes();
            keep[at] = byte;
            entry.keep = i32::from_le_bytes(keep);
        }
        at @ 4..=5 => {
            let mut unread = entry.unread.to_le_bytes();
            unread[at - 4] = byte;
            entry.unread = u16::from_le_bytes(unread);
        }
        8 => entry.spell = byte,
        9 => entry.reach = byte,
        0xa => entry.least = byte,
        0xb => entry.at_home = byte,
        _ => {}
    }
}

const ON: u16 = 0x3fe;
const OFF: u16 = 0x3ff;

/// The first command; a command's number is its token less this.
const COMMANDS: u16 = 0x404;

/// The operand that asks about a building rather than a spell.
const BUILDING: u16 = 0x44c;

/// The kinds of value.
const NUMBER: i32 = 0;
const VARIABLE: i32 = 1;
const GAME: i32 = 2;

/// The game's values from 1000 on that are a computer player's
/// attributes.
const ATTRIBUTES: i32 = 1000;

/// The players' turn (`0x461510`): for each tribe in the game not
/// beaten, the computer's player runs its script and the rest of its turn
/// (`0x4615f0`, only some of it ported); a tribe the computer does not
/// play only sees to the land it may build on (`0x4f6c20`).
pub fn turn(world: &mut World) {
    // No computer player does anything in the opening phase (`0x46155c`).
    if world.opening.is_some() {
        return;
    }
    // While Armageddon is on nobody plays (bit `0x100000` of `0x895da4`).
    if world.armageddon.is_some() {
        return;
    }
    for tribe in Tribe::ALL {
        let state = &world.tribes[tribe.index()];
        let beaten = !state.in_play || state.out > 0x60;
        // Nor does one that has made its last stand.
        if beaten || state.last_stand {
            continue;
        }
        if state.player != 1 {
            crate::territory::turn(world, tribe);
            continue;
        }
        before(world, tribe);
        crate::tasks::mark_gone(world, tribe);
        run(world, tribe);
        // Then a task takes a step, but on two turns in 64: on one the
        // player has its ideas for new tasks, and on the other, with a
        // middle, it works out how far its land reaches.
        let turn = world.tick + tribe.index() as u64;
        if (turn + 0xd) & 0x3f == 0 {
            reach(world, tribe);
        } else if (turn + 1) & 0x3f == 0 {
            crate::ideas::think(world, tribe);
        } else {
            crate::tasks::turn(world, tribe);
        }
        crate::defend::turn(world, tribe);
        let blasted = crate::shore_blast::turn(world, tribe);
        crate::huts::share_out(world, tribe);
        crate::territory::turn(world, tribe);
        // (`0x4c6680` never acts.)
        // Its shaman casts at enemies but on a turn she blasted some into
        // the sea.
        if !blasted {
            crate::shaman_spells::turn(world, tribe);
        }
        crate::to_fetch::now_and_then(world, tribe);
        crate::to_sail::now_and_then(world, tribe);
        crate::boat_sea::now_and_then(world, tribe);
        crate::attacked::turn(world, tribe);
    }
}

/// How far a computer player's land reaches from its middle (at
/// `0x4616a0`): the half cells to the furthest of its tribe's buildings,
/// each way the short way round, as a distance in cells, and attribute
/// `0xe` more. It only grows.
fn reach(world: &mut World, tribe: Tribe) {
    let Some(middle) = world.tribes[tribe.index()].computer.middle else {
        return;
    };
    let apart = |a: u8, b: u8| {
        let d = (a as i32 - b as i32).abs();
        if d > 0x80 { 0x100 - d } else { d }
    };
    let furthest = world
        .things()
        .filter(|thing| {
            thing.tribe == Some(tribe) && matches!(thing.class, pop_world::ThingClass::Building(_))
        })
        .map(|thing| {
            let dx = apart(middle as u8, (thing.pos.x >> 8) as u8 & 0xfe);
            let dz = apart((middle >> 8) as u8, (thing.pos.z >> 8) as u8 & 0xfe);
            dx * dx + dz * dz
        })
        .max()
        .unwrap_or(0);
    let computer = &mut world.tribes[tribe.index()].computer;
    let reach = (crate::fights::square_root(furthest as u32) >> 1) as i32
        + computer.attributes[ATTRIBUTE_REACH] as i32;
    if (computer.reach as i32) < reach {
        computer.reach = reach as u8;
    }
}

/// The attribute added to how far a player's land reaches.
const ATTRIBUTE_REACH: usize = 0xe;

/// What a computer player does before its script (`0x4615f0`): its wait
/// goes down, and while it uses its buckets each comes due in turn.
fn before(world: &mut World, tribe: Tribe) {
    let computer = &mut world.tribes[tribe.index()].computer;
    computer.wait = computer.wait.saturating_sub(1);
    if computer.flags & flags::BUCKETS != 0 {
        for bucket in &mut computer.buckets {
            if bucket.left == 0 {
                continue;
            }
            bucket.left -= 1;
            if bucket.left == 0 && bucket.times != 0 {
                bucket.times -= 1;
                if bucket.times != 0 {
                    bucket.left = (bucket.size as u16) << 6;
                }
            }
        }
    }
}

fn run(world: &mut World, tribe: Tribe) {
    let Some(mut tokens) = world.scripts[tribe.index()]
        .as_mut()
        .map(|script| std::mem::take(&mut script.tokens))
    else {
        return;
    };
    let mut script = Run {
        world,
        tribe,
        tokens: &mut tokens,
        at: 1,
    };
    script.blocks();
    if let Some(script) = world.scripts[tribe.index()].as_mut() {
        script.tokens = tokens;
    }
}

/// A script being run: where it has got to.
struct Run<'a> {
    world: &'a mut World,
    tribe: Tribe,
    tokens: &'a mut Vec<u16>,
    at: usize,
}

impl Run<'_> {
    fn token(&self) -> u16 {
        self.tokens.get(self.at).copied().unwrap_or(END_OF_SCRIPT)
    }

    /// The next token, moving on to it.
    fn next(&mut self) -> u16 {
        self.at += 1;
        self.token()
    }

    /// What the value the next token names is, moving on to it.
    fn next_value(&mut self) -> i32 {
        let index = self.next();
        self.value(index)
    }

    /// The number the next token's value holds, moving on to it.
    fn next_number(&mut self) -> i32 {
        let index = self.next();
        self.number_of(index)
    }

    /// The blocks the script is made of, one after another.
    fn blocks(&mut self) {
        if self.token() == END_OF_SCRIPT {
            return;
        }
        loop {
            self.at += 1;
            self.statements();
            self.at += 1;
            if self.token() == END_OF_SCRIPT || self.at >= self.tokens.len() {
                return;
            }
        }
    }

    /// The statements up to the end of a block (`0x48c980` after its
    /// first token).
    fn statements(&mut self) {
        while self.token() != END {
            if self.at >= self.tokens.len() || !self.statement() {
                return;
            }
        }
    }

    /// A block: past its beginning, its statements and its end.
    fn block(&mut self) {
        self.at += 1;
        self.statements();
        self.at += 1;
    }

    /// Passes over a block without running it, from its beginning to past
    /// its end.
    fn pass_over(&mut self) {
        let mut depth = 0;
        loop {
            match self.token() {
                BEGIN => depth += 1,
                END => depth -= 1,
                _ => {}
            }
            self.at += 1;
            if depth == 0 || self.at >= self.tokens.len() {
                return;
            }
        }
    }

    /// One statement, leaving the script at the next. False for a token
    /// that is no statement, on which the original would go round for
    /// ever.
    fn statement(&mut self) -> bool {
        match self.token() {
            IF => self.choose(),
            EVERY => self.every(),
            DO => self.command(),
            SET | INCREASE | DECREASE => self.set(),
            MULTIPLY | DIVIDE => self.multiply(),
            // A token of 0 is made the end of the block.
            0 => self.tokens[self.at] = END,
            _ => return false,
        }
        true
    }

    /// `IF` a condition, a block, perhaps `ELSE` and another, and the
    /// token that ends it.
    fn choose(&mut self) {
        self.at += 1;
        if self.condition() {
            self.block();
            if self.token() == ELSE {
                self.at += 1;
                self.pass_over();
            }
        } else {
            self.pass_over();
            if self.token() == ELSE {
                self.at += 1;
                self.block();
            }
        }
        self.at += 1;
    }

    /// `EVERY` so many turns, perhaps put off by so many, a block: run on
    /// the turns on which the tribe's number, the world's turn and the
    /// offset added have none of the bits of the first value
    /// (which a script gives as a power of two less one).
    fn every(&mut self) {
        let mask = self.next_number();
        let mut offset = 0;
        if self.next() != BEGIN {
            offset = self.value(self.token());
            self.at += 1;
        }
        let turn = self.world.tick as i32;
        if mask & (self.tribe.index() as i32 + turn + offset) != 0 {
            self.pass_over();
        } else {
            self.block();
        }
    }

    /// A condition (`0x48f130`, `0x48f230`), leaving the script past it.
    /// Both halves of `AND` and `OR` are weighed.
    fn condition(&mut self) -> bool {
        let operator = self.token();
        match operator {
            GREATER..=AT_MOST => {
                let a = self.next_value();
                let b = self.next_value();
                self.at += 1;
                match operator {
                    GREATER => a > b,
                    LESS => a < b,
                    EQUAL => a == b,
                    NOT_EQUAL => a != b,
                    AT_LEAST => a >= b,
                    _ => a <= b,
                }
            }
            AND | OR => {
                self.at += 1;
                let a = self.condition();
                let b = self.condition();
                if operator == AND { a && b } else { a || b }
            }
            _ => false,
        }
    }

    /// Removes the effects of models 66, 75, 79 and 85 in the cells
    /// every other half cell of a square about one, `reach` cells either
    /// way (`0x4f1ed0`), as a trigger's going takes them: a glow only
    /// fades.
    fn put_out(&mut self, (x, z): (u8, u8), reach: i32) {
        let first = |at: u8| at.wrapping_sub(reach.wrapping_mul(2) as u8);
        for row in 0..=2 * reach {
            for column in 0..=2 * reach {
                let x = first(x).wrapping_add((column * 2) as u8);
                let z = first(z).wrapping_add((row * 2) as u8);
                let found: Vec<pop_world::ThingId> = self
                    .world
                    .things
                    .in_cell((x >> 1) as usize, (z >> 1) as usize)
                    .filter(|&id| {
                        self.world.things.get(id).is_some_and(|thing| {
                            matches!(
                                thing.class,
                                ThingClass::Marker(
                                    7,
                                    effect::EMBER | effect::SMOKE | effect::GLOW | FLAME
                                )
                            )
                        })
                    })
                    .collect();
                for id in found {
                    match self.world.things.get_mut(id) {
                        Some(thing) if thing.class == ThingClass::Marker(7, effect::GLOW) => {
                            thing.effect = Some(Effect::Glow { life: GLOW_FADES });
                        }
                        _ => {
                            self.world.things.remove(id);
                        }
                    }
                }
            }
        }
    }

    /// `SET`, `INCREASE` or `DECREASE` a variable or attribute by a value
    /// (`0x48ef00`).
    fn set(&mut self) {
        let operator = self.token();
        let to = self.next();
        let by = self.next_value();
        self.at += 1;
        self.change(to, |was| match operator {
            SET => by,
            INCREASE => was.wrapping_add(by),
            _ => was.wrapping_sub(by),
        });
    }

    /// `MULTIPLY` or `DIVIDE` two values into a variable or attribute
    /// (`0x48ed90`); a division by 0 gives 0.
    fn multiply(&mut self) {
        let operator = self.token();
        let to = self.next();
        let a = self.next_value();
        let b = self.next_value();
        self.at += 1;
        self.change(to, |_| match operator {
            MULTIPLY => a.wrapping_mul(b),
            _ if b == 0 => 0,
            _ => a.wrapping_div(b),
        });
    }

    /// Changes the variable or attribute the value of `index` names; an
    /// attribute keeps the low byte.
    fn change(&mut self, index: u16, how: impl FnOnce(i32) -> i32) {
        let (kind, which) = self.entry(index);
        let computer = &mut self.world.tribes[self.tribe.index()].computer;
        match kind {
            VARIABLE => {
                if let Some(variable) = computer.variables.get_mut(which as usize) {
                    *variable = how(*variable);
                }
            }
            GAME => {
                if let Some(attribute) = which
                    .checked_sub(ATTRIBUTES)
                    .and_then(|at| computer.attributes.get_mut(at as usize))
                {
                    *attribute = how(*attribute as i32) as u8;
                }
            }
            _ => {}
        }
    }

    fn entry(&self, index: u16) -> (i32, i32) {
        self.world.scripts[self.tribe.index()]
            .as_ref()
            .and_then(|script| script.values.get(index as usize).copied())
            .unwrap_or((NUMBER, 0))
    }

    /// The first trigger of a cell.
    fn trigger_in(&self, cell: (usize, usize)) -> Option<pop_world::ThingId> {
        self.world.things.in_cell(cell.0, cell.1).find(|&id| {
            self.world
                .things
                .get(id)
                .is_some_and(|thing| thing.trigger.is_some())
        })
    }

    /// Has the player told a message of the scripts'.
    fn tell(&mut self, message: i32, sort: u8) {
        let text = self.world.rules.message_texts.get(message as usize);
        if let Some(&text) = text {
            self.world.told.push(Told {
                text,
                lasts: 0,
                opens: false,
                sort,
                goes_shut: false,
            });
        }
    }

    fn show(&mut self, show: Show) {
        self.world.shows.push((self.world.tick, show));
    }

    /// Puts a number into the variable an operand names.
    fn store(&mut self, to: u16, number: i32) {
        let (_, which) = self.entry(to);
        let computer = &mut self.world.tribes[self.tribe.index()].computer;
        if let Some(variable) = computer.variables.get_mut(which as usize) {
            *variable = number;
        }
    }

    /// The number a value's entry holds, whatever its kind.
    fn number_of(&self, index: u16) -> i32 {
        self.entry(index).1
    }

    /// What a value is (`0x48f350`).
    fn value(&mut self, index: u16) -> i32 {
        let (kind, which) = self.entry(index);
        match kind {
            NUMBER => which,
            VARIABLE => self.variable(which),
            GAME => self.game_value(which),
            _ => 0,
        }
    }

    fn variable(&self, which: i32) -> i32 {
        let computer = &self.world.tribes[self.tribe.index()].computer;
        computer.variables.get(which as usize).copied().unwrap_or(0)
    }

    /// One of the game's values, by its number.
    fn game_value(&mut self, which: i32) -> i32 {
        let world = &*self.world;
        let me = self.tribe.index();
        let state = &world.tribes[me];
        let tribe = |index: i32| Tribe::ALL[index as usize];
        match which {
            // The world's turn (`0x89d188`).
            0 => world.tick as i32,
            // How many people the tribe, or the tribes by number, have.
            1 => census::everyone(world, self.tribe),
            2..=5 => census::everyone(world, tribe(which - 2)),
            // How many wild men there are.
            10 => world.wild_men,
            // A computer player's mana, by tribe.
            11..=14 => world.tribes[(which - 11) as usize].mana_pool,
            1000..=0x417 => state.computer.attributes[(which - ATTRIBUTES) as usize] as i32,
            0x418 => state.mana_pool,
            // What a charge of each spell costs.
            0x419..=0x428 => self.spell_cost(which - 0x418),
            0x429 => self.spell_cost(18),
            0x4da => self.spell_cost(19),
            // How many of its buildings stand finished, or are there at
            // all once the script has asked for that, by number.
            0x42a..=0x439 => self.buildings(me, which - 0x429),
            0x43a..=0x479 => {
                let of = (which - 0x43a) / 16;
                self.buildings(of as usize, (which - 0x43a) % 16 + 1)
            }
            // How many people it has of each kind, by model, and each
            // tribe has.
            0x47a..=0x47f => state.people[(which - 0x479) as usize] as i32,
            0x480..=0x497 => {
                let of = (which - 0x480) / 6;
                world.tribes[of as usize].people[((which - 0x480) % 6 + 1) as usize] as i32
            }
            // Numbers that stand for themselves: spells, buildings,
            // kinds of people and the like.
            0x4a0..=0x4af => which - 0x49f,
            0x4b0 => 0x12,
            0x4b1..=0x4b6 => which - 0x4af,
            0x4b7..=0x4be => which - 0x4b6,
            0x4c0 => 10,
            0x4c1 => 11,
            0x4c2..=0x4c5 => which - 0x4b5,
            0x4c6..=0x4c8 => 0,
            0x4c9 => 999,
            // How many more tasks the player has room for
            // (`0x462750`).
            0x4d4 => {
                let busy = state
                    .computer
                    .tasks
                    .iter()
                    .filter(|task| task.in_use())
                    .count();
                (pop_world::computer::TASKS - busy) as i32
            }
            // A number from 0 to 99, drawn from the game's seed.
            0x4d5 => (self.world.random.next() % 100) as i32,
            // Where the human player is looking, and which way.
            0x4d7 => world.tribes[0].view_angle as i16 as i32,
            0x4d8 => ((world.tribes[0].view.x >> 8) & 0xfe) as i32,
            0x4d9 => ((world.tribes[0].view.z >> 8) & 0xfe) as i32,
            0x4db => 0x13,
            0x4dc => 0x11,
            0x4dd => 0x15,
            0x4de => 0x14,
            // How many of its vehicles are ready to be used (`0x4f2340`).
            0x4ca => crate::to_sail::ready(world, self.tribe),
            // Not ported: the counts at `0x9608ac`, `0xa1f`, `0xba7` and
            // `0xbab` of the tribes' records, and what `0x4f3350` works
            // out.
            _ => 0,
        }
    }

    fn spell_cost(&self, model: i32) -> i32 {
        self.world
            .rules
            .spells
            .get(model as usize)
            .map_or(0, |spell| spell.cost)
    }

    /// How many buildings of a number a tribe has finished; or, the first
    /// time it is asked after the script asked for it, how many there are
    /// at all, finished or not.
    fn buildings(&mut self, of: usize, number: i32) -> i32 {
        let computer = &mut self.world.tribes[self.tribe.index()].computer;
        let all = computer.flags & flags::COUNT_ALL != 0;
        computer.flags &= !flags::COUNT_ALL;
        let state = &self.world.tribes[of];
        let counts = if all {
            &state.standing
        } else {
            &state.finished
        };
        counts.get(number as usize).copied().unwrap_or(0) as i32
    }

    /// `DO` a command (`0x48cc60`), leaving the script past its operands.
    fn command(&mut self) {
        let command = self.next().wrapping_sub(COMMANDS);
        let first = self.at + 1;
        let tribe = self.tribe.index();
        match command {
            // Switch one of what the player is to be doing on or off.
            0x00..=0x09 | 0x0b..=0x14 | 0x16 | 0x17 => {
                let on = self.next();
                self.switch(on, 1 << command);
                self.at += 1;
            }
            // The same, for the state of defending a place, which also
            // keeps the place while it is on.
            0x0a => {
                let x = self.next_value();
                let z = self.next_value();
                let on = self.next();
                self.switch(on, 1 << command);
                self.at += 1;
                let computer = &mut self.world.tribes[tribe].computer;
                if computer.states & (1 << command) != 0 {
                    computer.flags |= flags::DEFEND;
                    computer.defend_at = (z as u8 as u16) << 8 | x as u8 as u16;
                } else {
                    computer.flags &= !flags::DEFEND;
                }
            }
            // The shaman is to cast a spell at a marker (`0x492b40`,
            // `0x4f6a10`): a task of kind `0xe`, made with the spell, the
            // marker and a number not read.
            0x24 => {
                let spell = self.next_value();
                let marker = self.next_value();
                let unread = self.next_value();
                self.at += 1;
                crate::to_cast::ask(self.world, self.tribe, spell, marker, unread);
            }
            // How many times a tribe's shaman has cast a spell, into a
            // variable (`0x492790`).
            0x30 => {
                let operand = self.next();
                let whose = if (0x45e..=0x461).contains(&operand) {
                    operand as i32 - 0x45e
                } else {
                    self.value(operand)
                };
                let spell = self.next_value();
                let to = self.next();
                self.at += 1;
                let casts = usize::try_from(whose)
                    .ok()
                    .and_then(|whose| self.world.tribes.get(whose))
                    .and_then(|state| state.casts.get(usize::try_from(spell).ok()?))
                    .copied()
                    .unwrap_or(0);
                let (_, which) = self.entry(to);
                let computer = &mut self.world.tribes[tribe].computer;
                if let Some(variable) = computer.variables.get_mut(which as usize) {
                    *variable = casts as i32;
                }
            }
            // Whether the next attack can get to something of a tribe's
            // (`0x491db0`): a marker (token `0x42e`), a building of a
            // kind (`0x42f`) or the shaman (`0x430`), as an attack looks
            // for it. Into the variable goes 1 if one of the player's
            // people can find a way there from the middle of its land, 0
            // if not, -1 with nothing to go to or nobody to try. With the
            // fourth value set and a way found, the next attack goes
            // there.
            0x5e => {
                let operand = self.next();
                let whose = if (0x45e..=0x461).contains(&operand) {
                    operand as i32 - 0x45e
                } else {
                    self.value(operand)
                };
                let what = match self.next() {
                    0x42f => 1,
                    0x430 => 2,
                    _ => 0,
                };
                let which = self.next_value();
                let keep = self.next_value();
                let to = self.next();
                self.at += 1;
                let told = reachable(self.world, self.tribe, whose, what, which, keep != 0);
                let (_, number) = self.entry(to);
                let computer = &mut self.world.tribes[tribe].computer;
                if let Some(variable) = computer.variables.get_mut(number as usize) {
                    *variable = told;
                }
            }
            // Where to watch for enemies, and how far.
            0x25 => {
                self.at += 1;
                self.world.tribes[tribe].computer.flags &= !flags::WATCH;
            }
            0x26 => {
                let marker = self.next_value();
                self.at += 1;
                let computer = &mut self.world.tribes[tribe].computer;
                computer.flags |= flags::WATCH;
                computer.watch_marker = marker as u8;
            }
            0x27 => {
                let reach = self.next_value();
                self.at += 1;
                self.world.tribes[tribe].computer.watch_reach = reach as u8;
            }
            // The number a value has in the script, not what it is.
            0x35 => {
                let number = self.next_number();
                self.at += 1;
                self.world.tribes[tribe].computer.number = number as u16;
            }
            0x51 | 0x52 | 0x59 | 0x5f..=0x64 | 0x6c => {
                self.at += 1;
                let flag = match command {
                    0x51 | 0x52 => flags::BY_51,
                    0x59 => flags::BY_59,
                    0x5f | 0x60 => flags::BY_5F,
                    0x61 | 0x62 => flags::BY_61,
                    0x63 | 0x64 => flags::BY_63,
                    _ => flags::COUNT_ALL,
                };
                let computer = &mut self.world.tribes[tribe].computer;
                if matches!(command, 0x52 | 0x60 | 0x62 | 0x64) {
                    computer.flags &= !flag;
                } else {
                    computer.flags |= flag;
                }
            }
            0x86 => {
                let operand = self.next();
                let choice = if (0x45e..=0x461).contains(&operand) {
                    operand as i32 - 0x45e
                } else {
                    self.value(operand)
                };
                self.at += 1;
                self.world.tribes[tribe].computer.choice = choice as u8;
            }
            // An entry of the spells its shaman may cast where she finds
            // enemies (`0x4902e0`): the spell, the mana to keep over its
            // cost, a number not read, how many enemies there must be at
            // the least, and whether it is for the tribe's own land.
            0x50 => {
                let index = self.next_value();
                let spell = self.next_value();
                let keep = self.next_value();
                let unread = self.next_value();
                let least = self.next_value();
                let at_home = self.next_value();
                self.at += 1;
                let spells = &mut self.world.tribes[tribe].computer.spells;
                if let Some(entry) = usize::try_from(index).ok().and_then(|i| spells.get_mut(i)) {
                    entry.spell = spell as u8;
                    entry.keep = keep;
                    entry.unread = unread as u16;
                    entry.least = least as u8;
                    entry.at_home = at_home as u8;
                }
            }
            // A charge more of a spell for a tribe, the player's or
            // another's (`0x490150`).
            0x57 => {
                let spell = self.next_value();
                let operand = self.next();
                let whose = if (0x45e..=0x461).contains(&operand) {
                    operand as i32 - 0x45e
                } else {
                    self.value(operand)
                };
                self.at += 1;
                if let (Ok(spell), Some(whose)) =
                    (usize::try_from(spell), Tribe::from_owner(whose as i8))
                {
                    crate::mana::one_charge(self.world, whose, spell);
                }
            }
            // Mana for a tribe, the player's or another's, to come in
            // with the rest it has come by (`0x4919e0`).
            0x6e => {
                let operand = self.next();
                let whose = if (0x45e..=0x461).contains(&operand) {
                    operand as i32 - 0x45e
                } else {
                    self.value(operand)
                };
                let mana = self.next_value();
                self.at += 1;
                if let Some(whose) = Tribe::from_owner(whose as i8) {
                    let state = &mut self.world.tribes[whose.index()];
                    state.mana_in = state.mana_in.wrapping_add(mana);
                }
            }
            // The fires, smoke and glows in the cells of a square about
            // a half cell go (`0x490ba0`).
            0xab => {
                let x = self.next_value();
                let z = self.next_value();
                let reach = self.next_value();
                self.at += 1;
                self.put_out((x as u8, z as u8), reach);
            }
            // One of a kind into the player's guard tower about a half
            // cell (`0x4925e0`).
            0x45 => {
                let kind = self.next_value();
                let x = self.next_value();
                let z = self.next_value();
                self.at += 1;
                let at = (z as u8 as u16) << 8 | x as u8 as u16;
                crate::to_tower::send_to(self.world, self.tribe, kind, at);
            }
            // The wild men in the cells of a square about a half cell, so
            // many cells each way, are spared (`0x491350`, `0x4f1fe0`).
            0xa2 => {
                let x = self.next_value();
                let z = self.next_value();
                let reach = self.next_value();
                self.at += 1;
                spare(self.world, (z as u8 as u16) << 8 | x as u8 as u16, reach);
            }
            // Whether the shaman is to make the tribe a site of its own:
            // off, the cells about the site are nobody's.
            0x88 => {
                let on = self.next();
                self.at += 1;
                let state = &mut self.world.tribes[tribe];
                match on {
                    ON => state.no_site = false,
                    OFF => {
                        state.no_site = true;
                        let site = state.site;
                        crate::site::mark(&mut self.world.land, site, None);
                    }
                    _ => {}
                }
            }
            // The player makes no site of its own, and the cells about
            // its site are nobody's (`0x48e1ea`).
            0xa5 => {
                self.at += 1;
                crate::prison::no_site(self.world, Tribe::Blue);
            }
            // The player makes a site of its own again, its shaman sent
            // to it as the loader does; on a prison's cell she is held
            // in it (`0x4f1b90`).
            0xaf => {
                self.at += 1;
                self.world.tribes[Tribe::Blue.index()].no_site = false;
                crate::prison::hold_shaman(self.world, Tribe::Blue);
            }
            // Whether fights are quick: off, they are.
            0xb0 => {
                let on = self.next();
                self.at += 1;
                match on {
                    ON => self.world.quick_fights = false,
                    OFF => self.world.quick_fights = true,
                    _ => {}
                }
            }
            // Use the buckets or not.
            0x90 => {
                let on = self.next();
                self.at += 1;
                let computer = &mut self.world.tribes[tribe].computer;
                match on {
                    ON => computer.flags |= flags::BUCKETS,
                    OFF => computer.flags &= !flags::BUCKETS,
                    _ => {}
                }
            }
            // A guard tower to lay out and build at a half cell, x and z
            // (`0x4e5530`); or a model of building (`0x4e54e0`), its
            // fourth value read and not used.
            0x36 | 0x4f => {
                let x = self.next_value();
                let z = self.next_value();
                let model = if command == 0x4f {
                    let model = self.next_value();
                    self.next_value();
                    model
                } else {
                    BuildingKind::GuardTower.number() as i32
                };
                self.at += 1;
                let at = (x as u8 as u16) | (z as u8 as u16) << 8;
                crate::ideas::build_at(self.world, self.tribe, model as u32, at);
            }
            // People sent to worship the stone head by a marker: how many,
            // and the marker.
            0x44 => {
                let count = self.next_value();
                let marker = self.next_value();
                self.at += 1;
                crate::to_worship::make(self.world, self.tribe, count, marker);
            }
            // Whether wood is brought to the middle of the land.
            0x89 => {
                let on = self.next();
                self.at += 1;
                let computer = &mut self.world.tribes[tribe].computer;
                match on {
                    ON => computer.flags |= flags::WOOD,
                    OFF => computer.flags &= !flags::WOOD,
                    _ => {}
                }
            }
            // Where wood is brought from (`0x4f2220`): the rings, and the
            // half cell.
            0x8a => {
                let first = self.next_value();
                let last = self.next_value();
                let x = self.next_value();
                let z = self.next_value();
                self.at += 1;
                let computer = &mut self.world.tribes[tribe].computer;
                computer.wood_rings = (first as u8, last as u8);
                computer.wood_at = (x as u8 as u16) | (z as u8 as u16) << 8;
            }
            // How long a spell's bucket takes.
            0x91 => {
                let spell = self.next_value();
                let size = self.next_value();
                self.at += 1;
                let computer = &mut self.world.tribes[tribe].computer;
                if let Some(bucket) = computer.buckets.get_mut(spell as usize) {
                    bucket.size = size as u8;
                }
            }
            // A place (`0x4f5280`) or the place of a marker (`0x4f44b0`)
            // to keep.
            0x29 => {
                let x = self.next_value();
                let z = self.next_value();
                self.at += 1;
                let computer = &mut self.world.tribes[tribe].computer;
                computer.flags |= flags::PLACE;
                computer.place = (x as u8 as u16) | (z as u8 as u16) << 8;
            }
            // A preacher sent to preach at a marker (`0x4f4520`).
            0x2e => {
                let marker = self.next_value();
                self.at += 1;
                crate::to_preach::preach_at(self.world, self.tribe, marker as i16);
            }
            // So many ghosts sent to haunt tribe 0 (`0x4f44d0`).
            0x2f => {
                let count = self.next_value();
                self.at += 1;
                crate::to_haunt::make(self.world, self.tribe, count);
            }
            0x2d => {
                let marker = self.next_value();
                self.at += 1;
                let at = crate::tasks::marker(self.world, marker as i16);
                let computer = &mut self.world.tribes[tribe].computer;
                computer.flags |= flags::MARKER;
                computer.marker = at;
            }
            // Which side of the place to build about its buildings go on
            // (`0x4f3db0`).
            0x42 => {
                let side = self.next_value();
                self.at += 1;
                self.world.tribes[tribe].computer.side = side as u8;
            }
            0xa8 => {
                let limit = self.next_value();
                self.at += 1;
                self.world.tribes[tribe].computer.limit = limit as u8;
            }
            // How many people of a tribe (or wild men) stand in a square
            // of cells about a marker, `reach` cells each way, into a
            // variable (`0x492680`, `0x4f54f0`).
            0x28 => {
                let operand = self.next();
                let owner = match operand {
                    0x422 => -1,
                    0x45e..=0x461 => operand as i32 - 0x45e,
                    _ => self.value(operand),
                };
                let marker = self.next_value();
                let reach = self.next_value();
                let to = self.next();
                self.at += 1;
                let at = crate::tasks::marker(self.world, marker as i16);
                let count = people_about(self.world, at, reach, owner);
                let (_, which) = self.entry(to);
                let computer = &mut self.world.tribes[tribe].computer;
                if let Some(variable) = computer.variables.get_mut(which as usize) {
                    *variable = count;
                }
            }
            // The height of the land at the corner of a marker's cell,
            // into a variable (`0x492920`).
            0x39 => {
                let marker = self.next_value();
                let to = self.next();
                self.at += 1;
                let at = crate::tasks::marker(self.world, marker as i16);
                let (x, z) = ((at as u8 >> 1) as i32, ((at >> 8) as u8 >> 1) as i32);
                let height = self.world.land.height(x, z) as i32;
                let (_, which) = self.entry(to);
                let computer = &mut self.world.tribes[tribe].computer;
                if let Some(variable) = computer.variables.get_mut(which as usize) {
                    *variable = height;
                }
            }
            // How many times more the trigger on a cell, given in half
            // cells, may go off, into a variable (`0x491c30`, `0x4f2900`;
            // 0 with no trigger there).
            0x67 => {
                let x = self.next_value();
                let z = self.next_value();
                let to = self.next();
                self.at += 1;
                let cell = ((x as u8 >> 1) as usize, (z as u8 >> 1) as usize);
                let times = self
                    .world
                    .things()
                    .filter(|thing| thing.pos.cell() == cell)
                    .find_map(|thing| thing.trigger)
                    .map_or(0, |trigger| trigger.times as i8 as i32);
                let (_, which) = self.entry(to);
                let computer = &mut self.world.tribes[tribe].computer;
                if let Some(variable) = computer.variables.get_mut(which as usize) {
                    *variable = times;
                }
            }
            // Train so many people of a kind now (`0x4e6640`).
            0x43 => {
                let count = self.next_value();
                let kind = self.next_value();
                self.at += 1;
                crate::ideas::train_now(self.world, self.tribe, count, kind);
            }
            // A place to send people to, and how many of each kind
            // (`0x48ff60`).
            0x3f => {
                let entry = self.next_value();
                let markers = [self.next_value(), self.next_value()];
                let people = [
                    self.next_value(),
                    self.next_value(),
                    self.next_value(),
                    self.next_value(),
                ];
                self.at += 1;
                let computer = &mut self.world.tribes[tribe].computer;
                let markers = markers.map(|marker| marker as i8);
                let people = people.map(|count| count.clamp(0, 100) as u8);
                match usize::try_from(entry) {
                    Ok(index) if index < computer.entries.len() => {
                        computer.entries[index] = MarkerEntry { markers, people };
                    }
                    // Past the last, the original writes on into the
                    // spells that follow (`0x4c6`), as level 11's script
                    // does with entry 10.
                    Ok(index) => {
                        let from = 8 * (index - computer.entries.len());
                        let bytes = [
                            markers[0] as u8,
                            markers[1] as u8,
                            people[0],
                            people[1],
                            people[2],
                            people[3],
                        ];
                        for (at, byte) in (from..).zip(bytes) {
                            set_spell_byte(&mut computer.spells, at, byte);
                        }
                    }
                    Err(_) => {}
                }
            }
            // Guard about a marker, or between two (`0x4929c0`).
            0x37 | 0x38 => {
                let first = self.next_value();
                let second = if command == 0x38 {
                    self.next_value()
                } else {
                    -1
                };
                let people = [
                    self.next_value(),
                    self.next_value(),
                    self.next_value(),
                    self.next_value(),
                ];
                // With ghosts or not.
                self.next();
                self.at += 1;
                crate::tasks::guard_markers(self.world, self.tribe, [first, second], people);
            }
            // An attack (`0x48fc50`): a task of kind `0x14`, made with
            // the tribe, how many, what (a marker, a kind of building or
            // a person) and which, spells, whether by vehicle, and
            // markers to go by and to cast at.
            0x1f => {
                let operand = self.next();
                let whose = if (0x45e..=0x461).contains(&operand) {
                    operand as i32 - 0x45e
                } else {
                    self.value(operand)
                };
                let count = self.next_value();
                let what = match self.next() {
                    0x42f => 1,
                    0x430 => 2,
                    _ => 0,
                };
                let which = self.next_value();
                let made_with = self.next_value();
                let spells = [
                    self.next_value() as u8,
                    self.next_value() as u8,
                    self.next_value() as u8,
                ];
                let vehicles = match self.next() {
                    0x437 => 1,
                    0x438 => 2,
                    _ => 0,
                };
                let other = self.next_value() as u8;
                let by = self.next_value();
                let cast_at = self.next_value() as u8;
                let last = self.next_value() as u8;
                self.at += 1;
                if let Some(whose) = Tribe::from_owner(whose as i8) {
                    let orders = crate::to_war::Orders {
                        tribe: whose,
                        count,
                        what,
                        which,
                        made_with,
                        spells,
                        vehicles,
                        other,
                        by,
                        cast_at,
                        last,
                    };
                    crate::to_war::make(self.world, self.tribe, orders);
                }
            }
            // Send people to the places of up to four entries, one after
            // another (`0x490440`), held to the task if the flag is set,
            // which it uses up.
            0x40 => {
                let entries = [
                    self.next_value(),
                    self.next_value(),
                    self.next_value(),
                    self.next_value(),
                ];
                self.at += 1;
                let computer = &mut self.world.tribes[tribe].computer;
                let hold = computer.flags & flags::BY_59 != 0;
                computer.flags &= !flags::BY_59;
                crate::tasks::to_markers(self.world, self.tribe, entries, hold);
            }
            // Call back those guarding or patrolling about the places of
            // up to four entries (`0x492090`, `0x4f3720`): each is told to
            // walk to the corner of the half cell in the middle of the
            // tribe's land (`0x43b2a0`).
            0x41 => {
                let entries = [
                    self.next_value(),
                    self.next_value(),
                    self.next_value(),
                    self.next_value(),
                ];
                self.at += 1;
                let middle = crate::to_build::middle(&self.world.tribes[tribe].computer) & 0xfefe;
                let to = WorldPos::new((middle & 0xff) << 8, middle & 0xff00);
                for entry in entries {
                    let Some(&record) = usize::try_from(entry)
                        .ok()
                        .and_then(|entry| self.world.tribes[tribe].computer.entries.get(entry))
                    else {
                        continue;
                    };
                    let [first, second] = record.markers;
                    if first == -1 {
                        continue;
                    }
                    let at = crate::tasks::marker(self.world, first.into());
                    let then =
                        (second != -1).then(|| crate::tasks::marker(self.world, second.into()));
                    for id in crate::tasks::guarding_about(self.world, self.tribe, at, then) {
                        crate::huts::tell(self.world, id, Order::Walk(to));
                    }
                }
            }
            // The player has lost, or won (`0x49a1f0`, `0x49a1c0`): what
            // the next look at the tribes goes by.
            0x8d => {
                self.at += 1;
                self.world.tribes[Tribe::Blue.index()].told_lost = true;
            }
            0x8e => {
                self.at += 1;
                self.world.tribes[Tribe::Blue.index()].told_won = true;
            }
            // How many charges a tribe has of a spell, into a variable
            // (`0x492860`).
            0x31 => {
                let operand = self.next();
                let of = match operand {
                    0x45e..=0x461 => operand as i32 - 0x45e,
                    _ => self.value(operand),
                };
                let spell = self.next_value();
                let to = self.next();
                self.at += 1;
                let charges = self
                    .world
                    .tribes
                    .get(of as usize)
                    .and_then(|state| state.charges.get(spell as usize))
                    .map_or(0, |&charges| (charges & 0xf) as i32);
                self.store(to, charges);
            }
            // Whether the tribe has a spell, which is to say a charge of
            // it, or may build a building once, into a variable
            // (`0x492500`).
            0x46 => {
                let what = self.next();
                let model = self.next_value();
                let to = self.next();
                self.at += 1;
                let state = &self.world.tribes[tribe];
                let has = match what {
                    BUILDING => state.buildings_once & 1 << (model & 0x1f) != 0,
                    _ => state
                        .charges
                        .get(model as usize)
                        .is_some_and(|&charges| charges & 0xf != 0),
                };
                self.store(to, has as i32);
            }
            // How many of a tribe's people listen to a preacher, into a
            // variable (`0x4913f0`, `0x4f21f0`).
            0x8c => {
                let operand = self.next();
                let of = match operand {
                    0x45e..=0x461 => operand as i32 - 0x45e,
                    _ => self.value(operand),
                };
                let to = self.next();
                self.at += 1;
                let listening = self
                    .world
                    .things()
                    .filter(|thing| thing.tribe.map(|tribe| tribe.index() as i32) == Some(of))
                    .filter(|thing| {
                        thing
                            .person
                            .is_some_and(|person| person.state == pop_world::State(23))
                    })
                    .count();
                self.store(to, listening as i32);
            }
            // Whether the tribe's shaman is free to be sent to war: she is
            // there, held to no task, and no attack counts on her
            // (`0x4f2840`).
            0x6b => {
                let to = self.next();
                self.at += 1;
                let free = crate::spells::shaman(self.world, self.tribe)
                    .and_then(|shaman| self.world.things.get(shaman))
                    .and_then(|shaman| shaman.person)
                    .is_some_and(|person| person.held == 0)
                    && !self.world.tribes[tribe].computer.tasks.iter().any(|task| {
                        task.in_use()
                            && task.kind == crate::to_war::KIND
                            && task.more[crate::to_war::SHARES + 5] != 0
                    });
                self.store(to, free as i32);
            }
            // Sets off the trigger in a marker's cell (`0x4fbf40`).
            0x7b => {
                let marker = self.next_value();
                self.at += 1;
                let at = crate::tasks::marker(self.world, marker as i16);
                let cell = ((at as u8 >> 1) as usize, (at >> 9) as usize);
                if let Some(trigger) = self
                    .trigger_in(cell)
                    .and_then(|id| self.world.things.get_mut(id))
                    .and_then(|thing| thing.trigger.as_mut())
                {
                    trigger.flags |= pop_world::trigger::SET_OFF;
                }
            }
            // Takes away the trigger on a cell, given in half cells
            // (`0x4f2160`).
            0x8f => {
                let x = self.next_value();
                let z = self.next_value();
                self.at += 1;
                let cell = ((x as u8 >> 1) as usize, (z as u8 >> 1) as usize);
                if let Some(id) = self.trigger_in(cell)
                    && let Some(pos) = self.world.things.get(id).map(|thing| thing.pos)
                {
                    self.world.things.remove(id);
                    crate::heads::go_with_trigger(self.world, pos);
                }
            }
            // Stakes everything on one attack, or takes that back
            // (`0x48e6c0`).
            0xc1 => {
                let on = self.next();
                self.at += 1;
                match on {
                    ON => crate::last_stand::make(self.world, self.tribe),
                    OFF => self.world.tribes[tribe].last_stand = false,
                    _ => {}
                }
            }
            // Sends all its people to a marker (`0x4e6440`).
            0x3a => {
                let marker = self.next_value();
                self.at += 1;
                crate::to_marker::make(self.world, self.tribe, marker);
            }
            // So many of its people are to follow its shaman
            // (`0x4e68e0`), and those following her are to come home
            // (`0x4f3280`).
            0x4a => {
                let count = self.next_value();
                self.at += 1;
                crate::to_escort::make(self.world, self.tribe, count);
            }
            0x4b => {
                self.at += 1;
                crate::to_escort::recall(self.world, self.tribe);
            }
            // Looks for a finished building of a model that a tribe has
            // near a half cell, and puts how far off it is into a
            // variable (`0x492240`, `0x4f30a0`).
            0x4e => {
                let model = self.next_value();
                let x = self.next_value();
                let z = self.next_value();
                let operand = self.next();
                let of = match operand {
                    0x45e..=0x461 => operand as i32 - 0x45e,
                    _ => self.value(operand),
                };
                let reach = self.next_value().wrapping_mul(2);
                let to = self.next();
                self.at += 1;
                let off = building_off(self.world, of, model, (x as u8, z as u8), reach);
                self.store(to, off);
            }
            // Shows the player a message, by its number (`0x48ea80`,
            // `0x48eae0`).
            0x92..=0x94 => {
                let message = self.next_value();
                self.at += 1;
                self.tell(message, (command - 0x91) as u8);
            }
            // Gives the last message so many turns (`0x430f30`).
            0x97 => {
                let turns = self.next_value();
                self.at += 1;
                if let Some(told) = self.world.told.last_mut() {
                    told.lasts = turns.clamp(0, u16::MAX as i32) as u16;
                }
            }
            // Has the last message thrown away as it is shut
            // (`0x48eb10`, read at `0x431c22`). Only a message of the
            // third sort has the bit that goes with it.
            0x98 => {
                self.at += 1;
                if let Some(told) = self.world.told.last_mut() {
                    told.goes_shut = told.sort == 3;
                }
            }
            // Has the last message open of itself (`0x48ecd0`).
            0x9f => {
                self.at += 1;
                if let Some(told) = self.world.told.last_mut() {
                    told.opens = true;
                }
            }
            // The same about a place (`0x491040`): the message, a half
            // cell and the way to face there.
            0x95 => {
                let message = self.next_value();
                let (_x, _z, _angle) = (self.next_value(), self.next_value(), self.next_value());
                self.at += 1;
                self.tell(message, 1);
            }
            // Has so many of its firewarriors patrol round four markers
            // in boats or balloons (`0x4923b0`).
            0x49 => {
                let count = self.next_value();
                let markers = [(); 4].map(|_| self.next_value());
                let vehicle = self.next();
                self.at += 1;
                let model = match vehicle {
                    0x450 => 1,
                    0x451 => 3,
                    _ => markers[0] as u8,
                };
                crate::to_patrol::make(self.world, self.tribe, count, markers, model);
            }
            // The player's camera put at a place (`0x4901e0`): a half
            // cell and the way to face.
            0x53 => {
                let x = self.next_value() as u8;
                let z = self.next_value() as u8;
                let angle = self.next_value();
                self.at += 1;
                self.show(Show::Look { x, z, angle });
            }
            // The player held off, or let go.
            0x54 | 0x55 => {
                self.at += 1;
                self.show(Show::Held(command == 0x54));
            }
            // A flight of the camera: begun, set off, stopped, whether
            // it may be skipped, and its moves, turns, zooms and end
            // (`0x448ec0` on).
            0xb1..=0xb3 => {
                self.at += 1;
                self.show(match command {
                    0xb1 => Show::New,
                    0xb2 => Show::Start,
                    _ => Show::Stop,
                });
            }
            0xb4 => {
                let on = self.next();
                self.at += 1;
                match on {
                    ON => self.show(Show::Skippable(true)),
                    OFF => self.show(Show::Skippable(false)),
                    _ => {}
                }
            }
            0xb5 => {
                let x = self.next_value() as u8;
                let z = self.next_value() as u8;
                let from = self.next_value() as u16;
                let over = self.next_value() as u16;
                self.at += 1;
                self.show(Show::Move { x, z, from, over });
            }
            0xb6 | 0xb7 => {
                let value = self.next_value();
                let from = self.next_value() as u16;
                let over = self.next_value() as u16;
                self.at += 1;
                self.show(if command == 0xb6 {
                    Show::Turn {
                        angle: value,
                        from,
                        over,
                    }
                } else {
                    Show::Zoom {
                        percent: value as i8,
                        from,
                        over,
                    }
                });
            }
            0xb9 => {
                let x = self.next_value() as u8;
                let z = self.next_value() as u8;
                // 0 asks about a head, 1 about a building (`0x4908e0`).
                let head = self.next_value() == 0;
                let from = self.next_value() as u16;
                let over = self.next_value() as u16;
                self.at += 1;
                self.show(Show::Help {
                    x,
                    z,
                    head,
                    from,
                    over,
                });
            }
            0xba => {
                let x = self.next_value() as u8;
                let z = self.next_value() as u8;
                let angle = self.next_value();
                let percent = self.next_value() as i8;
                self.at += 1;
                self.show(Show::End {
                    x,
                    z,
                    angle,
                    percent,
                });
            }
            _ => {
                // Not ported: its operands are passed over.
                self.at = first + operands(command);
            }
        }
    }

    /// Sets or clears bits of what the player is to be doing as the
    /// operand says.
    fn switch(&mut self, on: u16, bits: u32) {
        let computer = &mut self.world.tribes[self.tribe.index()].computer;
        match on {
            ON => computer.states |= bits,
            OFF => computer.states &= !bits,
            _ => {}
        }
    }
}

/// How far off a tribe's first finished building of a model is that lies
/// within a reach of a half cell along both axes: the mean of the half
/// cells it is off along x and along z, each with its sign; 0 with none
/// (`0x4f30a0`).
fn building_off(world: &World, of: i32, model: i32, at: (u8, u8), reach: i32) -> i32 {
    let apart = |there: u8, here: u8| {
        let d = there as i32 - here as i32;
        if d < -0x80 {
            d + 0x100
        } else if d > 0x80 {
            d - 0x100
        } else {
            d
        }
    };
    // Newest first, as a tribe's list of buildings has them.
    world
        .things
        .turn_order()
        .into_iter()
        .filter_map(|id| world.things.get(id))
        .filter(|thing| thing.tribe.map(|tribe| tribe.index() as i32) == Some(of))
        .filter(|thing| {
            matches!(thing.class, ThingClass::Building(kind) if kind.number() as i32 == model)
                && thing.building.is_some_and(|building| building.finished())
        })
        .find_map(|thing| {
            let x = apart((thing.pos.x >> 8) as u8 & 0xfe, at.0);
            let z = apart((thing.pos.z >> 8) as u8 & 0xfe, at.1);
            (x.abs() <= reach && z.abs() <= reach).then_some((x + z) / 2)
        })
        .unwrap_or(0)
}

/// Spares the wild men in the cells of a square about a half cell,
/// `reach` cells each way (`0x4f1fe0`).
fn spare(world: &mut World, at: u16, reach: i32) {
    let side = reach * 2 + 1;
    let (x0, z0) = (
        (at as u8).wrapping_sub((reach * 2) as u8),
        ((at >> 8) as u8).wrapping_sub((reach * 2) as u8),
    );
    for dz in 0..side {
        for dx in 0..side {
            let x = x0.wrapping_add((dx * 2) as u8) >> 1;
            let z = z0.wrapping_add((dz * 2) as u8) >> 1;
            let there: Vec<_> = world.things.in_cell(x as usize, z as usize).collect();
            for id in there {
                if let Some(thing) = world.things.get_mut(id)
                    && thing.class == ThingClass::Person(pop_world::PersonKind::Wild)
                    && let Some(person) = thing.person.as_mut()
                {
                    person.spared = true;
                }
            }
        }
    }
}

/// How many people of an owner (-1 for wild men) are in the cells of a
/// square about a half cell, `reach` cells each way (`0x4f54f0`).
fn people_about(world: &World, at: u16, reach: i32, owner: i32) -> i32 {
    let side = reach * 2 + 1;
    let (x0, z0) = (
        (at as u8).wrapping_sub((reach * 2) as u8),
        ((at >> 8) as u8).wrapping_sub((reach * 2) as u8),
    );
    let mut count = 0;
    for dz in 0..side {
        for dx in 0..side {
            let x = x0.wrapping_add((dx * 2) as u8) >> 1;
            let z = z0.wrapping_add((dz * 2) as u8) >> 1;
            count += world
                .things
                .in_cell(x as usize, z as usize)
                .filter_map(|id| world.things.get(id))
                .filter(|thing| {
                    matches!(thing.class, ThingClass::Person(_))
                        && thing.tribe.map_or(-1, |tribe| tribe.index() as i32) == owner
                })
                .count() as i32;
        }
    }
    count
}

/// How many operands each command takes, as the scripts that come with
/// the game use them.
fn operands(command: u16) -> usize {
    match command {
        0x1f => 13,
        0x38 | 0x3f => 7,
        0x37 | 0x49 | 0x4e | 0x50 => 6,
        0x5e | 0xb9 => 5,
        0x28 | 0x40 | 0x41 | 0x4f | 0x8a | 0x95 | 0xb5 | 0xba => 4,
        0x0a | 0x24 | 0x30 | 0x31 | 0x45 | 0x46 | 0x53 | 0x67 | 0xa2 | 0xab | 0xb6 | 0xb7
        | 0xbc => 3,
        0x29 | 0x36 | 0x39 | 0x43 | 0x44 | 0x57 | 0x6e | 0x72 | 0x74 | 0x87 | 0x8c | 0x8f
        | 0x91 | 0xa4 | 0xbb => 2,
        0x4b
        | 0x51
        | 0x52
        | 0x54
        | 0x55
        | 0x59
        | 0x5f..=0x64
        | 0x6c
        | 0x71
        | 0x77
        | 0x78
        | 0x7e
        | 0x82
        | 0x8d
        | 0x8e
        | 0x99..=0x9f
        | 0xa1
        | 0xa5
        | 0xa9
        | 0xaa
        | 0xad
        | 0xaf
        | 0xb1..=0xb3
        | 0xbd
        | 0x25
        | 0x3d => 0,
        _ => 1,
    }
}
