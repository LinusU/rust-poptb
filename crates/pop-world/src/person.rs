//! What a person is doing.
//!
//! The original runs every person as a small machine: a state, a stage
//! within the state, and a handful of numbers that mean different things
//! from state to state. That is kept as it is, since what a person does
//! next, and every random number it draws on the way, hangs on it. What
//! each state does is in `pop-sim`.

use crate::{PersonKind, Random, ThingId, WorldPos};

/// What a person is in the middle of, by the original's number for it.
/// The ones whose behaviour is known have names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct State(pub u8);

impl State {
    /// Not in the world.
    pub const NONE: State = State(0);
    /// Standing for a while, then back to what its kind does by default.
    pub const WAITING: State = State(1);
    /// Dying: gone on its next turn, leaving its soul.
    pub const DYING: State = State(3);
    /// Drowning in the sea.
    pub const DROWNING: State = State(2);
    /// Walking one way and then another, for good.
    pub const STROLLING: State = State(4);
    /// A wild man on his way to a tree.
    pub const TO_TREE: State = State(5);
    /// A wild man on his way to the water's edge.
    pub const TO_WATER: State = State(6);
    /// What a wild man does by default: walks a bit, stands a bit.
    pub const ROAMING: State = State(8);
    /// What a follower does by default: whatever its orders say.
    pub const UNDER_ORDERS: State = State(10);
    /// Picked by its tribe's player for a task, waiting until the task
    /// has gathered all it wants (see `tasks` in `pop-sim`).
    pub const TO_TASK: State = State(14);
    /// A wild man at the tree he went to.
    pub const AT_TREE: State = State(15);
    /// A wild man standing in the shallows.
    pub const AT_WATER: State = State(16);
    /// A follower whose orders are done, going to the cell it rests in.
    pub const TO_REST: State = State(17);
    /// A follower with nothing to do, on its own spot in its cell.
    pub const AT_EASE: State = State(19);
    /// Inside a building.
    pub const INSIDE: State = State(21);
    /// A shaman casting a spell, standing with her arms up.
    pub const CASTING: State = State(22);
    /// Caught up in a whirlwind, going round and up with it.
    pub const WHIRLED: State = State(24);
    /// Stung by a swarm, running about.
    pub const STUNG: State = State(26);
    /// Sunk into a swamp.
    pub const SWAMPED: State = State(27);
    /// The angel of death's one state.
    pub const FLYING: State = State(28);
    /// On fire, running about.
    pub const BURNING: State = State(31);
    /// Turned to something that caught its eye.
    /// Fighting another hand to hand.
    pub const MELEE: State = State(25);
    /// Set on another, or set upon, and not yet hand to hand.
    pub const FIGHTING: State = State(29);
    /// In a vehicle with nothing to do.
    pub const IN_VEHICLE: State = State(30);
    pub const STARING: State = State(34);
    /// Stopped to look at the player, a building having been laid out
    /// near it.
    pub const LOOKING_UP: State = State(35);
    /// A firewarrior shot at and knocked off its feet, shooting back
    /// as it finds them (see `fights` in `pop-sim`).
    pub const SHOOTING_BACK: State = State(36);
    /// A shaman told to cast a spell, going until she is near enough.
    pub const TO_CAST: State = State(38);
    /// In Armageddon's arena (see `armageddon` in `pop-sim`).
    pub const ARMAGEDDON: State = State(39);
    /// In the angel of death's claws (see `angel` in `pop-sim`).
    pub const CARRIED: State = State(40);
    /// Celebrating, the player having won.
    pub const CELEBRATING: State = State(41);
    /// Struck down by Lightning: it stands still a while, then dies
    /// (see `people` in `pop-sim`).
    pub const STRUCK: State = State(44);

    /// Whether going into the state leaves the speed as it was. Every
    /// other state begins with a fresh draw of it.
    pub fn keeps_speed(self) -> bool {
        matches!(self.0, 10 | 22 | 40)
    }

    /// Whether one leaving the state watches for enemies there and then
    /// (bit 1 at `0x5a6f7a` of the state's row, `0x4d27cb`).
    pub fn watches_on_leaving(self) -> bool {
        matches!(self.0, 10 | 23 | 25 | 36 | 43)
    }

    /// Whether a person in the state stops to look up when a building is
    /// laid out near it (flag 8 of the state's row at `0x5a6f79`): one
    /// standing about, resting or inside.
    pub fn looks_up(self) -> bool {
        matches!(self.0, 1 | 13 | 17 | 18 | 19 | 21 | 30)
    }

    /// Whether going into the state gives up a spot to stand on (flag 4
    /// of the state's row at `0x5a6f79`).
    pub fn leaves_spot(self) -> bool {
        matches!(
            self.0,
            2 | 3 | 4 | 7 | 10 | 13 | 18 | 20 | 23 | 24 | 25 | 26 | 27 | 29 | 43 | 44
        )
    }

    /// Whether a firewarrior in the state turns on one who shoots it
    /// (bit 8 at `0x5a6f7a` of the state's row): under orders, or
    /// resting, at ease or the like.
    pub fn turns_on_shooter(self) -> bool {
        matches!(self.0, 10 | 17 | 18 | 19 | 43)
    }

    /// Whether going into the state leaves [`Person::work`] as it was.
    pub fn keeps_work(self) -> bool {
        matches!(self.0, 11 | 12 | 14 | 25)
    }
}

/// The state of a person and the numbers that go with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Person {
    pub state: State,
    /// The state it was in before this one.
    pub came_from: State,
    /// How far into the state it is. In some states a plain count instead.
    pub stage: u8,
    /// The stage has just begun and has yet to set itself up.
    pub entered: bool,
    /// Turns left of whatever the stage is timing.
    pub countdown: i16,
    /// The thing the state is about: the tree walked to, who is stared at.
    pub target: Option<ThingId>,
    /// The thing it is at work on. A few states keep it from the state
    /// before; going into any other forgets it.
    pub work: Option<ThingId>,
    /// Where it is going in the end. The walking step steers by
    /// [`crate::Motion::aim`], which is this or a place on the way.
    pub goal: WorldPos,
    /// What it has been told to do: a queue of orders (`0x8b`), carried
    /// out one after another from the place it is at (`0xa6`).
    pub orders: [Option<Order>; ORDERS],
    pub at: u8,
    /// An order before its queue (`0x9b`), as the game gives one to
    /// fight: it is carried out first, and the queue left as it was.
    pub over: Option<Order>,
    /// The order before its queue is cancelled.
    pub over_cancelled: bool,
    /// The order first in its queue is one not to stop and fight for
    /// (bit `0x40` of the order's flags), as those of a last stand are.
    pub heedless: bool,
    /// One following the shaman has its place in the ring about her
    /// (`0xae`).
    pub rank: u8,
    /// Which places of the queue hold an order that is cancelled (bit 1
    /// of the order's flags), one bit a place: what it was about is gone.
    pub cancelled: u8,
    /// The order is new: on its next turn the person drops what it is
    /// doing for it.
    pub new_order: bool,
    /// The next time it looks for something to do it first walks back
    /// towards its tribe, as one just converted does (flag `0x40000` of
    /// `0x10`).
    pub go_back: bool,
    /// Under an order that keeps it to its feet, a guard's or a patrol's
    /// (flag 8 of `0x10`): it takes no vehicle on its way.
    pub keeps_to_foot: bool,
    /// Picked to go by vehicle, or unloaded from one, by its player's
    /// attack (flag `0x2000` of `0x14`): it takes no other on its way,
    /// until it is let go of the task.
    pub shuns_vehicles: bool,
    /// A wild man the level's script set apart (bit 2 of `0x7f`): no hut
    /// makes a brave of him, and one converting him does not send the
    /// brave back.
    pub spared: bool,
    /// The half cell it stood in, plus one, when it was told to fight
    /// before its queue (`0x83`); 0 for none. Once its orders run out it
    /// goes back into its tribe's building there.
    pub came_from_cell: u16,
    /// A ghost, made by Ghost army (flag `0x800` of `0x10`): it is not
    /// counted with its tribe's people.
    pub ghost: bool,
    /// The middle of the cell it goes to rest in when it has no orders.
    pub rest: WorldPos,
    /// The cell its own spot to stand on is in.
    pub spot_cell: (u8, u8),
    /// Which of the six spots of the cell is its own; 0 for none yet.
    pub spot_slot: u8,
    /// How many share the cell with it, itself counted, as far as it
    /// knows. The spots lie further out the more they are. 0 when it
    /// found others there on choosing its spot.
    pub spot_sharers: u8,
    /// It counts among those who have a spot in a cell.
    pub has_spot: bool,
    /// The sharers of its cell have changed and it is to find its place
    /// among them again.
    pub respot: bool,
    /// Turns it has stood at ease.
    pub idle: u16,
    /// How long it stays invisible, in eighths of its turns (`0xa3`,
    /// with flag `0x1000` of `0x10`); 0 if it is not.
    pub invisible: u8,
    /// How long it stays shielded, in eighths of its turns (`0xa5`, with
    /// flag `0x8000` of `0x14`); 0 if it is not.
    pub shielded: u8,
    /// The tribe that killed it (`0xb0`), credited when a shaman dies.
    /// Only Lightning notes it here so far.
    pub killer: Option<crate::Tribe>,
    /// How long its bloodlust lasts, in eighths of its turns (`0xb1`,
    /// with flag `0x80000` of `0x14`); 0 if it has none.
    pub bloodlust: u8,
    /// How long it stays hypnotised, in eighths of its turns (`0xac`,
    /// with flag `0x4000` of `0x10`), 0 if it is not; and the tribe it
    /// was of (`0xad`), which it goes back to.
    pub hypnotised: u8,
    pub hypnotised_from: Option<crate::Tribe>,
    /// What it is told to do is something to walk in a group for.
    pub groups: bool,
    /// Under an order to fight it made for the yard of a building, and
    /// judges whether it is there by where it is going (flag `0x80000`
    /// of `0x10`, `0x51c110`).
    pub to_yard: bool,
    /// It walks in a group.
    pub in_group: bool,
    /// It is being trained, inside a trainer of its tribe that trains
    /// (bit 4 of `0x76`): it does not watch for enemies.
    pub in_training: bool,
    /// An order to fetch wood has been taken from it since it last began
    /// one (bit 15 of `0x76`): beginning to fetch again, it keeps what
    /// wood it carries.
    pub had_fetch: bool,
    /// A firewarrior is at shooting (bit `0x200` of `0x76`), from when
    /// its shots go until it lowers its arms: seated in a vehicle, it is
    /// not turned the vehicle's way.
    pub shooting: bool,
    /// Turns until it next looks for others to walk with.
    pub until_group: u8,
    /// Which part of its task it is at, by the original's number. The
    /// tasks number their parts each in their own way.
    pub activity: u8,
    /// The activity is new and has yet to be set about.
    pub fresh: bool,
    /// Turns of standing about before it counts as free for a new task.
    /// While it levels the ground for a building, which of the corners
    /// it is at, and while it waits in the line at a building's door,
    /// its place in the line: the original keeps all three in one place.
    pub settling: u8,
    /// The wood it carries, a hundred to the log.
    pub wood: i16,
    /// It has gone into a building (bit `0x800000` of `0x0c`). It still
    /// takes its turns, but is off the map.
    pub inside: bool,
    /// How busy its tribe's player reckons it, for choosing whom to send
    /// on a task (bits 12 to 14 of `0x76`): see `busy` in `pop-sim`.
    pub busy: u8,
    /// Kept for work it was sent to on its own (bit 1 of `0x14`): set as
    /// it looks for work, cleared as an order is done or it is picked.
    pub kept: bool,
    /// Sent by its player's attack to fight where one of its own listens
    /// to an enemy preacher (bit 2 of `0x14`); a preacher of the attack
    /// so sent is not sent after the first enemy until it is at ease
    /// again.
    pub sent_to_listener: bool,
    /// It watches for enemies at the end of this turn, whatever its age
    /// (bit `0x800` of `0x14`): set as it leaves some states.
    pub watch_now: bool,
    /// It was given an order it has not begun, and the bit that says so
    /// was taken off by a firewarrior's shot that struck it (which marks
    /// with that bit, and takes it off everyone in the cell): it goes on
    /// as it was, and counts as having nothing to do until it begins the
    /// order (`0xa7` still 0). The original keeps no such flag; it is
    /// what its `0xa7` tells apart.
    pub unbegun: bool,
    /// A firewarrior shot at, turned on its shooter, kept as its
    /// [`Person::target`] (bit `0x10000` of `0x14`). Forgotten as the
    /// shooter is gone.
    pub turned_on: bool,
    /// Held to a task of its player's (`0xaf`, 99 when it is sent on
    /// one): while it is not 0 the person never counts as free.
    pub held: u8,
    /// For a wild man: how long until he next looks for a tree, counted
    /// down every fourth turn he is roaming.
    pub until_tree: u8,
    /// The same for going to the water.
    pub until_water: u8,
    /// How high above the ground it stands on watch in a guard tower
    /// (`0x1c`); 0 elsewhere.
    pub perch: i16,
    /// It stands in the line at a building's door (bit `0x20` of `0x14`),
    /// and who stands behind it (`0x85`).
    pub in_line: bool,
    pub behind: Option<ThingId>,
    /// The tribe a wild man being won over (state 32) goes to (`0x85`).
    pub won_by: Option<crate::Tribe>,
    /// Turns until it moves up to its right place in the line, the one
    /// ahead having gone (`0xa9`); 0 for none. In a boat or balloon hut
    /// the same byte is 1 while it is out for wood.
    pub moving_up: u8,
    /// In a boat or balloon hut, what it does there begins anew (bit
    /// `0x100` of `0x76`).
    pub anew: bool,
    /// Its life (`0x6e`), and the most it can have (`0x6c`), 0 for a
    /// kind whose life does not vary.
    pub life: i16,
    pub most_life: i16,
    /// How many have lately set on it (`0x31`), and the turns until
    /// that is forgotten (`0x32`). Enough have (flag `0x100000` of
    /// `0x10`; `0x200000` when a firewarrior set on it) and others look
    /// for someone else.
    pub attackers: u8,
    pub attacked_for: u8,
    pub beset: bool,
    pub beset_by_fire: bool,
    /// The fight it is in (`0x9d`).
    pub fight: Option<ThingId>,
    /// The vehicle it is in (`0x9f`).
    pub vehicle: Option<ThingId>,
    /// It has got out of a vehicle and not yet stood on the ground (flag
    /// `0x1000000` of `0x10`): it does not drown on the shore.
    pub out_of_vehicle: bool,
    /// The first frame of what it is shown doing (`0x33`). Only what it
    /// does in a fight goes by it; elsewhere it is left as it was.
    pub anim: u16,
    /// The frame of it that is shown (`0x39`), and whether the drawing is
    /// held at it (`0x37`). Only worshipping a stone head goes by them;
    /// the frames move on as it is drawn, which is not ported elsewhere.
    pub frame: u8,
    pub frame_held: bool,
    /// Turns left of a fidget (`0x7e`): while it lasts the person turns
    /// only so far each turn as to face its way when it ends, and then it
    /// is shown as before.
    pub fidgeting: u8,
    /// Its place among its tribe's people in Armageddon's arena
    /// (`0x74`): 1 on, or 0 for the shaman.
    pub arena_place: i16,
    /// Turns until one wandering about the arena makes for another place
    /// (`0xaa`).
    pub wander: i8,
    /// Turns it has left to burn (`0xa4`): every turn it smokes.
    pub burning: u8,
    /// How the angel of death flies, for it alone.
    pub wings: Option<Wings>,
    /// How it guards, while it carries out an order to guard.
    pub guard: Guarding,
    /// How it preaches, while it carries out an order to preach.
    pub preach: Preaching,
    /// Sent on by its player's attack, once there (flag `0x40` of
    /// `0x10`).
    pub sent_on: bool,
    /// Kept aboard a vehicle by its player's attack, to take it there
    /// (bit 1 of `0x7f`, `0x4f3b10`); cleared as it is held anew.
    pub stays_aboard: bool,
    /// A spy's disguise (`0xb2`): the tribe it is disguised as in the top
    /// two bits, and in the rest the turns left until it is on; until
    /// then it looks like one of its own. (What it looks like is not
    /// ported.)
    pub disguise: u8,
    /// A firewarrior's turns until it may shoot again (`0xb2`).
    pub reload: u8,
}

/// One carrying out an order to preach (kind 17), in bytes other states
/// keep other things in. How far about it it preaches is kept where one
/// waiting in a line keeps its turns to move up ([`Person::moving_up`],
/// `0xa9`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Preaching {
    /// It is shown doing one of the things it now and then does as it
    /// preaches (bit 1 of `0xb2`).
    pub showing: bool,
    /// Fewer than five listen to it (bit 2 of `0xb2`).
    pub few: bool,
    /// Someone listens to it (bit `0x40` of `0x76`).
    pub heard: bool,
}

/// One carrying out an order to guard (kind 11), in bytes other states
/// keep other things in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Guarding {
    /// What it does (`0xa9`): 0 fights as an order to fight would; 1
    /// goes to its place round the post; 2 stands there; 3 is shown
    /// saluting.
    pub doing: u8,
    /// What it does begins anew (bit `0x100` of `0x76`).
    pub anew: bool,
    /// It has been shown saluting (bit `0x80` of `0x76`).
    pub saluted: bool,
    /// Its place round the post (`0xae`).
    pub place: u8,
}

/// How the angel of death flies (state 28). Some of these are bytes
/// other people keep other things in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wings {
    /// How it moves (`0x67`): 0 straight on, 1 and 5 hovering about,
    /// 2 and 3 towards its waypoint, 4 turning, 6 on its heading, 7 not
    /// at all, 8 spinning.
    pub mode: u8,
    /// The speed it makes for (`0x68`), and the height (`0x6a`).
    pub speed_to: i16,
    pub height_to: i16,
    /// How high above the ground it hovers (`0x83`).
    pub above: i16,
    /// How fast it rises or sinks towards the height it makes for, at
    /// most (`0x99`).
    pub climb: i16,
    /// Turns left of breathing fire (`0x95`).
    pub breath: i16,
    /// Turns it has left (`0x97`).
    pub lasts: i16,
    /// Its life has run low (bit 1 of `0x93`), and something has struck
    /// it (bit 2).
    pub spent: bool,
    pub struck: bool,
    /// The step of its stage (`0xa8`), turns until it hovers elsewhere
    /// (`0xa9`), and a count its stages keep (`0xaa`).
    pub step: u8,
    pub hover: u8,
    pub count: i8,
    /// How many it has killed (`0xb2`).
    pub kills: u8,
}

/// How many orders a person's queue holds.
pub const ORDERS: usize = 8;

impl Person {
    /// Holds it to a task, or lets it go with 0 (`0x4f2440`).
    pub fn hold(&mut self, task: u8) {
        self.held = task;
        if task == 0 {
            self.shuns_vehicles = false;
        }
    }

    /// The order it is carrying out.
    pub fn order(&self) -> Option<Order> {
        self.over.or(self.orders[self.at as usize % ORDERS])
    }

    /// Marks that its orders are to be taken from it (`0x4364d0`), all
    /// of them.
    pub fn dropping_all(&mut self) {
        for place in 0..ORDERS {
            self.dropping(self.orders[place]);
        }
    }

    /// Marks that an order is to be taken from it.
    fn dropping(&mut self, order: Option<Order>) {
        self.had_fetch |= matches!(order, Some(Order::Fetch(..)));
    }

    /// Takes its orders away and gives it a new one, first in its queue.
    pub fn give(&mut self, order: Order) {
        self.dropping_all();
        self.orders = [None; ORDERS];
        self.orders[0] = Some(order);
        self.at = 0;
        self.cancelled = 0;
        self.over = None;
        self.over_cancelled = false;
        self.heedless = false;
        self.rank = 0;
        self.came_from_cell = 0;
        self.patrol();
    }

    /// Gives it an order before its queue (`0x436d00` with place -1,
    /// into `0x9b`), to drop what it is doing for.
    pub fn give_over(&mut self, order: Order) {
        self.over = Some(order);
        self.over_cancelled = false;
        self.new_order = true;
    }

    /// Adds an order to its queue (`0x435cb0`): at the first empty
    /// place from the one it has reached on, round the end to the first;
    /// with none empty, before the queue (`0x436d00` with -1).
    pub fn append(&mut self, order: Order) {
        let at = self.at as usize;
        match (0..ORDERS)
            .map(|step| (at + step) % ORDERS)
            .find(|&place| self.orders[place].is_none())
        {
            Some(place) => self.queue(place, order),
            None => self.give_over(order),
        }
    }

    /// Puts an order at a place of its queue. It forgets where it came
    /// from.
    pub fn queue(&mut self, at: usize, order: Order) {
        self.orders[at % ORDERS] = Some(order);
        self.cancelled &= !(1 << (at % ORDERS));
        self.came_from_cell = 0;
        self.patrol();
    }

    /// With an order put in its queue (`0x43b010`, from `0x436d00`): if
    /// none is before the queue, the first run of guarding or patrolling
    /// in the queue from its first place (empty places passed over), if
    /// it is more than one, becomes patrolling, each guarding the corner
    /// of the half cell it was about, and it is to drop what it is doing.
    fn patrol(&mut self) {
        if self.over.is_some() {
            return;
        }
        let watching =
            |order: &Option<Order>| matches!(order, Some(Order::Guard { .. } | Order::Patrol(_)));
        let Some(first) = self.orders.iter().position(watching) else {
            return;
        };
        let mut last = first;
        for at in first..ORDERS {
            match self.orders[at] {
                None => {}
                Some(Order::Guard { .. } | Order::Patrol(_)) => last = at,
                Some(_) => break,
            }
        }
        if last == first {
            return;
        }
        for order in &mut self.orders[first..=last] {
            if let Some(Order::Guard { cell: (x, z), .. }) = *order {
                *order = Some(Order::Patrol(WorldPos::new(
                    ((x & 0xfe) as u16) << 8,
                    ((z & 0xfe) as u16) << 8,
                )));
            }
        }
        self.new_order = true;
    }

    /// The first free place of its queue from the one it is at, going
    /// round.
    pub fn free_place(&self) -> Option<usize> {
        (0..ORDERS)
            .map(|step| (self.at as usize + step) % ORDERS)
            .find(|&at| self.orders[at].is_none())
    }

    /// Whether the order it is carrying out is cancelled.
    pub fn order_cancelled(&self) -> bool {
        if self.over.is_some() {
            return self.over_cancelled;
        }
        self.cancelled & 1 << (self.at as usize % ORDERS) != 0
    }

    /// Cancels the orders in its queue that are about a thing.
    pub fn cancel_about(&mut self, thing: ThingId) {
        for (at, order) in self.orders.iter().enumerate() {
            if order.is_some_and(|order| order.about() == Some(thing)) {
                self.cancelled |= 1 << at;
            }
        }
        if self.over.is_some_and(|order| order.about() == Some(thing)) {
            self.over_cancelled = true;
        }
    }

    /// Lets the order it has carried out go, and goes on to the next in
    /// its queue, if there is one: the first after it, going round.
    /// Whether there was. With none, the queue is empty, and it stays at
    /// the place it was at (`0x4366b0`). Patrolling goes round instead.
    pub fn next_order(&mut self) -> bool {
        let at = self.at as usize % ORDERS;
        // Patrolling goes round its queue (flag `0x8000` of the kind):
        // the order is kept, and the next patrolling after it, going
        // round, is taken up; cancelled ones on the way are let go. With
        // none, every order is let go.
        if self.over.is_none() && matches!(self.orders[at], Some(Order::Patrol(_))) {
            let next = (1..=ORDERS).map(|step| (at + step) % ORDERS).find(|&at| {
                if self.cancelled & 1 << at != 0 {
                    self.orders[at] = None;
                    self.cancelled &= !(1 << at);
                }
                matches!(self.orders[at], Some(Order::Patrol(_)))
            });
            if let Some(next) = next {
                self.at = next as u8;
                return true;
            }
            self.orders = [None; ORDERS];
            self.cancelled = 0;
            self.at = 0;
            return false;
        }
        // One before the queue is let go, and the queue looked through
        // from the place after the one it is at, that one last.
        if self.over.take().is_some() {
            self.over_cancelled = false;
        } else {
            self.dropping(self.orders[at]);
            self.orders[at] = None;
            self.cancelled &= !(1 << at);
        }
        // A cancelled one on the way is let go too.
        let next = (1..=ORDERS).map(|step| (at + step) % ORDERS).find(|&at| {
            if self.cancelled & 1 << at != 0 {
                self.dropping(self.orders[at]);
                self.orders[at] = None;
                self.cancelled &= !(1 << at);
            }
            self.orders[at].is_some()
        });
        match next {
            Some(next) => {
                self.at = next as u8;
                true
            }
            None => false,
        }
    }
}

/// Something a person can be told to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Walk to a place.
    Walk(WorldPos),
    /// Patrol (kind 25): walk to a place, as for a walk, and there go on
    /// to the next patrolling in the queue, going round, keeping this
    /// one. Two or more orders to guard in a row become it.
    Patrol(WorldPos),
    /// What a shaman starts a level with: go to where her tribe's
    /// reincarnation site is to be and make it.
    MakeSite(WorldPos),
    /// Work on a building that is being built, by its shape.
    Build(ThingId),
    /// Go into a building. A hut gives its own braves this order to call
    /// them in.
    Enter(ThingId),
    /// Go into a vehicle (kind `0x16`), and the cell, in half cells, it
    /// was in when told: one gone far from there is no longer gone after.
    Board(ThingId, u16),
    /// Get out of the vehicle it is in towards a place (kind `0x17`), at
    /// once.
    GetOut(WorldPos),
    /// Go to a stone head and worship it (kind 27), until it is gone.
    Worship(ThingId),
    /// A shaman's: go to a vault of knowledge and pray there until it
    /// opens, and empty it (kind 33).
    Pray(ThingId),
    /// Fetch wood from near a place. A hut that is to grow gives one of
    /// those inside it this order, before going back in. With nobody to
    /// take the wood in after, the order comes to know what asks where
    /// it is wanted (the thing at `0x04` of the order's record).
    Fetch(WorldPos, Option<ThingId>),
    /// A spy's: disguise itself as one of a tribe (kind 16).
    Disguise(u8),
    /// A spy's: sabotage the building that has taken the cell of a place
    /// (kind 15), the middle of a half cell.
    Sabotage(WorldPos),
    /// Fight the enemies about a cell (kind 21), given by the cell in
    /// half cells and how far about it, the same. One who watched at
    /// rest looked for buildings too (flag `0x10`), and what it saw may
    /// have been one (flag 2).
    Fight {
        cell: (u8, u8),
        reach: u8,
        buildings: bool,
        building: bool,
    },
    /// Guard about a cell (kind 11), given by the cell in half cells and
    /// how far about it along each axis, the same. Its post is made by
    /// the first to come to guard, and known to all who hold the order
    /// (the thing at `0x04` of the order's record).
    Guard {
        cell: (u8, u8),
        reach: (u8, u8),
        post: Option<ThingId>,
    },
    /// Lay down the wood it carries at a place (kind 9): it walks there,
    /// as for a walk, and near enough lays the wood down. A computer
    /// player sends those who bring wood to a building with it.
    LayWood(WorldPos),
    /// Go and fight about a cell (kind 19), as a computer player sends
    /// its people after an enemy: given by the cell in half cells and how
    /// far about it along each axis, the same. It is carried out as an
    /// order to fight is, but finding nobody there to go for it is done,
    /// without looking about itself, and it does not look in its own
    /// cell for one now and then.
    Attack { cell: (u8, u8), reach: (u8, u8) },
    /// Go for a thing (kind 28): a person, or the melee it is in, or a
    /// building. It is carried out as an order to go and fight about a
    /// cell is, but after the thing, wherever it goes; it is done once
    /// the thing is gone.
    AttackThing(ThingId),
    /// Follow its shaman (kind 30), keeping near her; done once she is
    /// gone or in a vehicle.
    Escort(ThingId),
    /// Follow a thing (kind 4): after it wherever it goes, and into the
    /// yard of a building it goes into, where it is done.
    Follow(ThingId),
    /// A preacher's: preach at a place (kind 17), drawing enemies about
    /// him to listen. He is given it as he comes to rest, and keeps at
    /// it until given another.
    Preach(WorldPos),
    /// A preacher's in a guard tower (kind 31): preach from it, at a
    /// place on the tower. He is given it as he goes in, and it is
    /// carried out as an order to preach is, but further.
    PreachFrom(WorldPos),
    /// A preacher's, given by himself as he sees enemies about him where
    /// he is not preaching (kind 32): preach where he stands. It is
    /// carried out as an order to preach is, but he first looks whether
    /// he may preach just there.
    PreachHere(WorldPos),
    /// Go to a discovery not found straight away (kind 29, `0x432961`), to
    /// the yard of a building on its cell, and wait there till it is
    /// found: one in its cell under this order finds it. No level has
    /// such a discovery.
    Find(ThingId),
    /// Take a building apart and carry off its wood (kind 10). An order
    /// to go into or build a building to be dismantled is this one.
    Dismantle(ThingId),
}

impl Order {
    /// The thing it is about, for the kinds that are cancelled when that
    /// thing is gone (flags `0x246` of the kind's row at `0x5a7dc4`).
    pub fn about(self) -> Option<ThingId> {
        match self {
            Self::Build(thing)
            | Self::Enter(thing)
            | Self::Board(thing, _)
            | Self::Worship(thing)
            | Self::Pray(thing)
            | Self::AttackThing(thing)
            | Self::Find(thing)
            | Self::Follow(thing)
            | Self::Escort(thing)
            | Self::Dismantle(thing) => Some(thing),
            Self::Walk(_)
            | Self::Patrol(_)
            | Self::GetOut(_)
            | Self::MakeSite(_)
            | Self::Fetch(..)
            | Self::LayWood(_)
            | Self::Fight { .. }
            | Self::Guard { .. }
            | Self::Attack { .. }
            | Self::Preach(_)
            | Self::PreachFrom(_)
            | Self::PreachHere(_)
            | Self::Disguise(_)
            | Self::Sabotage(_) => None,
        }
    }

    /// How far one carrying it out watches for enemies: 1 as far as one
    /// with nothing to do, 2 less far (the byte before the kind's row at
    /// `0x5a7dc4`). An order the game gave of itself (flag `0x20` of the
    /// order's) counts as 1 whatever its kind. Which of them a walk, a
    /// building or a going in is is not kept here: they are taken for
    /// the player's.
    pub fn watch_sort(self) -> u8 {
        match self {
            Self::Walk(_)
            | Self::Build(_)
            | Self::Enter(_)
            | Self::Board(..)
            | Self::GetOut(_)
            | Self::Fetch(..)
            | Self::LayWood(_)
            | Self::Attack { .. }
            | Self::AttackThing(_)
            | Self::Follow(_)
            | Self::Find(_)
            | Self::Sabotage(_)
            | Self::Dismantle(_) => 2,
            Self::MakeSite(_)
            | Self::Fight { .. }
            | Self::Guard { .. }
            | Self::Patrol(_)
            | Self::Preach(_)
            | Self::PreachFrom(_)
            | Self::PreachHere(_)
            | Self::Escort(_)
            | Self::Disguise(_) => 1,
            Self::Worship(_) | Self::Pray(_) => 3,
        }
    }

    /// Whether a firewarrior carrying it out turns on one who shoots it
    /// (flag `0x40` at 8 of the kind's row).
    pub fn turns_on_shooter(self) -> bool {
        matches!(
            self,
            Self::Escort(_)
                | Self::Walk(_)
                | Self::Build(_)
                | Self::Fetch(..)
                | Self::Enter(_)
                | Self::Dismantle(_)
                | Self::LayWood(_)
                | Self::Guard { .. }
                | Self::Attack { .. }
                | Self::AttackThing(_)
                | Self::Follow(_)
                | Self::Fight { .. }
                | Self::Board(..)
                | Self::Patrol(_)
                | Self::Find(_)
        )
    }

    /// Whether only a shaman may be given it (the first byte of the
    /// kind's row, `0x80`).
    pub fn shaman_only(self) -> bool {
        matches!(self, Self::MakeSite(_) | Self::Pray(_))
    }

    /// Whether those told to do it walk there in groups (flag `0x10` of
    /// the kind's row).
    pub fn walks_in_groups(self) -> bool {
        matches!(
            self,
            Self::Walk(_)
                | Self::Patrol(_)
                | Self::Board(..)
                | Self::Fetch(..)
                | Self::LayWood(_)
                | Self::Worship(_)
                | Self::Follow(_)
                | Self::Escort(_)
                | Self::AttackThing(_)
        )
    }
}

/// A wild man next goes to a tree after this long or up to as long again,
/// counted every fourth turn of roaming.
pub const TREE_WAIT: u32 = 32;
/// The same for going to the water.
pub const WATER_WAIT: u32 = 29;

/// A new wait: the least or up to as long again. One draw.
pub fn wait(random: &mut Random, least: u32) -> u8 {
    (least + random.next() % least) as u8
}

/// Whether a kind of person stands where it is when at ease, taking no
/// spot among those sharing a cell.
pub fn stands_alone(kind: PersonKind) -> bool {
    kind == PersonKind::Shaman
}

/// How near a kind of person has to come, on both axes, to have got to
/// where it was told to go. It goes by its size.
pub fn reach(kind: PersonKind) -> i32 {
    let size = if kind == PersonKind::Shaman { 5 } else { 12 };
    size * 32 + 56
}

/// How a kind of person moves.
#[derive(Debug, Clone, Copy)]
pub struct Gait {
    /// The most it turns in a turn.
    pub turn: i32,
    /// The longest step along either axis.
    pub longest_step: i32,
    /// The fastest it rises or falls.
    pub fastest_fall: i32,
}

impl Gait {
    pub fn of(kind: PersonKind) -> Self {
        let (turn, fastest_fall) = match kind {
            PersonKind::Wild => (256, 2048),
            PersonKind::AngelOfDeath => (2048, 256),
            _ => (256, 512),
        };
        Self {
            turn,
            longest_step: 192,
            fastest_fall,
        }
    }
}
