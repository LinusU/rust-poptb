//! Games of several human players, each on a computer of their own.
//!
//! The simulation plays the same from the same orders, so the players'
//! computers send each other only their orders, as the original's
//! packets, and where each player looks. Every turn is played by all of
//! them together: a player's orders are given for a turn a little ahead
//! of the one being played, and no computer plays a turn until it has
//! every player's word for it (lockstep). One computer hosts: the others
//! join it, it tells each which tribe is theirs and which level is
//! played, and it passes on what each sends to the rest.
//!
//! What goes over the wire is one JSON object to a line: first, from the
//! host, `{"tribe": T, "level": L, "players": N, "teams": [..]}` (and
//! `"spell"` and `"lives"`, if chosen); then, from each player
//! for each turn, `{"turn": N, "tribe": T, "orders": [[type, a, b], ...],
//! "view": [x, z, angle]}`. When a player leaves, the host tells the
//! rest `{"gone": T, "after": N}`: on the turn after its last word, N,
//! its tribe is taken out of the game.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use bevy::prelude::*;
use pop_sim::Command;
use pop_sim::players::Setup;
use pop_world::{Tribe, World, WorldPos};

use crate::game::View;

/// How many turns ahead of the one being played a player's orders are
/// given: time for them to reach the others.
const AHEAD: u64 = 3;

/// One player's word for a turn: its orders, and where it looks.
#[derive(Clone, Debug)]
struct Word {
    /// Which game of the level it is for: one more each time the level
    /// begins again.
    round: u32,
    turn: u64,
    tribe: usize,
    orders: Vec<(u8, u32, u32)>,
    view: Option<View>,
}

impl Word {
    fn to_line(&self) -> String {
        let mut line = serde_json::json!({
            "round": self.round,
            "turn": self.turn,
            "tribe": self.tribe,
            "orders": self.orders.iter().map(|&(kind, a, b)| [kind as u64, a as u64, b as u64]).collect::<Vec<_>>(),
        });
        if let Some(view) = self.view {
            line["view"] = serde_json::json!([view.at.x, view.at.z, view.angle]);
        }
        line.to_string()
    }

    fn from_line(line: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(line).ok()?;
        let orders = value["orders"]
            .as_array()?
            .iter()
            .map(|order| {
                Some((
                    order[0].as_u64()? as u8,
                    order[1].as_u64()? as u32,
                    order[2].as_u64()? as u32,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        let view = value.get("view").and_then(|view| {
            Some(View {
                at: WorldPos::new(view[0].as_u64()? as u16, view[1].as_u64()? as u16),
                angle: view[2].as_i64()? as i32,
            })
        });
        Some(Self {
            round: value["round"].as_u64().unwrap_or(0) as u32,
            turn: value["turn"].as_u64()?,
            tribe: value["tribe"].as_u64()? as usize,
            orders,
            view,
        })
    }
}

/// What comes in from the other players.
enum Heard {
    Word(Word),
    /// A player left: from the turn after `after` its tribe is played
    /// with no orders. The host, hearing its player is gone, works out
    /// `after` itself.
    Gone {
        tribe: usize,
        after: Option<u64>,
    },
}

/// What the host tells a player that joins.
pub struct Welcome {
    pub tribe: Tribe,
    pub level: u16,
    pub players: usize,
}

/// What was chosen, as the lines that pass it on say it.
pub fn write_setup(setup: &Setup, line: &mut serde_json::Value) {
    line["teams"] = serde_json::json!(setup.teams);
    if let Some(spell) = setup.spell {
        line["spell"] = spell.into();
    }
    if setup.lives != 0 {
        line["lives"] = setup.lives.into();
    }
    if let Some(spells) = setup.spells {
        line["spells"] = spells.into();
    }
    if let Some(buildings) = setup.buildings {
        line["buildings"] = buildings.into();
    }
    if setup.opening {
        line["opening"] = true.into();
    }
}

/// What a line says was chosen; what it does not say is as by default.
pub fn read_setup(line: &serde_json::Value) -> Setup {
    let mut setup = Setup::default();
    for (tribe, team) in setup.teams.iter_mut().enumerate() {
        *team = line["teams"][tribe].as_u64().unwrap_or(1) as u8;
    }
    setup.spell = line["spell"].as_u64().map(|spell| spell as u8);
    setup.lives = line["lives"].as_u64().unwrap_or(0) as u8;
    setup.spells = line["spells"].as_u64().map(|spells| spells as u32);
    setup.buildings = line["buildings"].as_u64().map(|bits| bits as u32);
    setup.opening = line["opening"] == true;
    setup
}

/// The game's link to the other players.
#[derive(Resource)]
pub struct Net {
    me: Tribe,
    players: usize,
    setup: Setup,
    /// The other players' computers: for the host each that joined, with
    /// its tribe; for one that joined, the host.
    peers: Vec<(Option<usize>, Mutex<TcpStream>)>,
    host: bool,
    inbox: Mutex<Receiver<Heard>>,
    /// Each turn's words so far, by round and turn, then by tribe.
    words: BTreeMap<(u32, u64), Vec<Option<Word>>>,
    /// The game of the level being played.
    round: u32,
    /// The turn the game was over on, if it is.
    over: Option<u64>,
    /// The last turn each tribe gave its word for.
    last: Vec<u64>,
    /// For each player that left, the last turn it gave its word for.
    gone: Vec<Option<u64>>,
    /// The next turn this player gives its word for.
    next: u64,
}

impl Net {
    /// Hosts a game of `players` on a port, and waits for the others to
    /// join: each is told its tribe (the second, the third, ...) and the
    /// level.
    pub fn host(port: u16, players: usize, level: u16, setup: Setup) -> Result<Self, String> {
        let listener =
            TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("port {port}: {e}"))?;
        let (send, inbox) = channel();
        let mut peers = Vec::new();
        for tribe in 1..players {
            eprintln!(
                "waiting on port {port} for {} more player(s)",
                players - tribe
            );
            let (mut stream, from) = listener.accept().map_err(|e| e.to_string())?;
            eprintln!("{from} joined as tribe {tribe}");
            let mut welcome =
                serde_json::json!({"tribe": tribe, "level": level, "players": players});
            write_setup(&setup, &mut welcome);
            writeln!(stream, "{welcome}").map_err(|e| e.to_string())?;
            listen(
                BufReader::new(stream.try_clone().map_err(|e| e.to_string())?),
                Some(tribe),
                send.clone(),
            );
            peers.push((Some(tribe), Mutex::new(stream)));
        }
        Ok(Self::new(Tribe::Blue, players, setup, peers, true, inbox))
    }

    /// Joins a game hosted at an address, and is told its tribe and the
    /// level.
    pub fn join(address: &str) -> Result<(Self, Welcome), String> {
        let stream = TcpStream::connect(address).map_err(|e| format!("{address}: {e}"))?;
        let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|e| e.to_string())?;
        let value: serde_json::Value =
            serde_json::from_str(&line).map_err(|e| format!("{address}: {e}"))?;
        let number = |name: &str| {
            value[name]
                .as_u64()
                .ok_or(format!("{address}: no {name} given"))
        };
        let tribe = Tribe::ALL
            .get(number("tribe")? as usize)
            .copied()
            .ok_or("no such tribe")?;
        let welcome = Welcome {
            tribe,
            level: number("level")? as u16,
            players: number("players")? as usize,
        };
        let (send, inbox) = channel();
        listen(reader, None, send);
        let net = Self::new(
            tribe,
            welcome.players,
            read_setup(&value),
            vec![(None, Mutex::new(stream))],
            false,
            inbox,
        );
        Ok((net, welcome))
    }

    fn new(
        me: Tribe,
        players: usize,
        setup: Setup,
        peers: Vec<(Option<usize>, Mutex<TcpStream>)>,
        host: bool,
        inbox: Receiver<Heard>,
    ) -> Self {
        let mut net = Self {
            me,
            players,
            setup,
            peers,
            host,
            inbox: Mutex::new(inbox),
            words: BTreeMap::new(),
            round: 0,
            over: None,
            last: vec![0; players],
            gone: vec![None; players],
            next: 0,
        };
        net.begin();
        net
    }

    /// Nobody gives orders for the first turns of a game: they are played
    /// while the first words are on their way.
    fn begin(&mut self) {
        for turn in 0..AHEAD {
            for tribe in 0..self.players {
                self.keep(Word {
                    round: self.round,
                    turn,
                    tribe,
                    orders: Vec::new(),
                    view: None,
                });
            }
        }
        self.next = AHEAD;
        self.over = None;
    }

    /// The level begins again, as the next round. Words for the rest of
    /// the last are let go; those who left stay gone.
    pub fn begin_again(&mut self) {
        self.round += 1;
        let round = self.round;
        self.words.retain(|&(at, _), _| at >= round);
        self.last = vec![0; self.players];
        for gone in self.gone.iter_mut().flatten() {
            *gone = AHEAD - 1;
        }
        self.begin();
    }

    /// The turn the game was over on, kept the first time it is seen.
    pub fn over_on(&mut self, turn: u64) -> u64 {
        *self.over.get_or_insert(turn)
    }

    /// Whether every other player has left.
    pub fn alone(&self) -> bool {
        (0..self.players).all(|tribe| tribe == self.me.index() || self.gone[tribe].is_some())
    }

    /// What was chosen for the game.
    pub fn setup(&self) -> Setup {
        self.setup
    }

    /// How many play.
    pub fn players(&self) -> usize {
        self.players
    }

    /// The tribes the human players play.
    pub fn tribes(&self) -> impl Iterator<Item = Tribe> {
        Tribe::ALL.into_iter().take(self.players)
    }

    fn keep(&mut self, word: Word) {
        if word.tribe >= self.players {
            return;
        }
        let words = self
            .words
            .entry((word.round, word.turn))
            .or_insert_with(|| vec![None; self.players]);
        let tribe = word.tribe;
        if word.round == self.round {
            self.last[tribe] = self.last[tribe].max(word.turn);
        }
        words[tribe] = Some(word);
    }

    fn send_line(&self, line: &str, except: Option<usize>) {
        for (tribe, stream) in &self.peers {
            if except.is_some() && *tribe == except {
                continue;
            }
            if let Ok(mut stream) = stream.lock()
                && let Err(e) = writeln!(stream, "{line}")
            {
                warn!("a player is gone: {e}");
            }
        }
    }

    fn send(&self, word: &Word, except: Option<usize>) {
        self.send_line(&word.to_line(), except);
    }

    /// The turn this player gives its word for next, if it is to give it
    /// now: no further ahead of the one being played than [`AHEAD`].
    pub fn giving(&self, playing: u64) -> Option<u64> {
        (self.next <= playing + AHEAD).then_some(self.next)
    }

    /// Gives this player's word for the next turn it has not given one
    /// for, if it is to give it now ([`Net::giving`]): the orders given
    /// since its last word, and where it looks.
    pub fn give(&mut self, playing: u64, orders: &mut Vec<Command>, looking: Option<View>) {
        if self.giving(playing).is_none() {
            return;
        }
        let me = self.me.index();
        let orders = orders
            .drain(..)
            .filter_map(|command| {
                let (tribe, kind, a, b) = command.to_packet()?;
                (tribe.index() == me).then_some((kind, a, b))
            })
            .collect();
        let word = Word {
            round: self.round,
            turn: self.next,
            tribe: me,
            orders,
            view: looking,
        };
        self.next += 1;
        self.send(&word, None);
        self.keep(word);
    }

    /// Takes in what the others sent; the host passes each word on to
    /// the rest.
    pub fn hear(&mut self) {
        let heard: Vec<Heard> = match self.inbox.lock() {
            Ok(inbox) => inbox.try_iter().collect(),
            Err(_) => Vec::new(),
        };
        for heard in heard {
            match heard {
                Heard::Word(word) => {
                    if self.host {
                        self.send(&word, Some(word.tribe));
                    }
                    self.keep(word);
                }
                // Every word of the one that left was passed on before
                // the host heard it was gone, so all know its last.
                Heard::Gone { tribe, after } if tribe < self.players => {
                    let after = after.unwrap_or(self.last[tribe]);
                    if self.host {
                        self.peers.retain(|(peer, _)| *peer != Some(tribe));
                        let line = serde_json::json!({"gone": tribe, "after": after});
                        self.send_line(&line.to_string(), None);
                    }
                    info!("the player of tribe {tribe} left after turn {after}");
                    self.gone[tribe] = Some(after);
                }
                Heard::Gone { .. } => {}
            }
        }
    }

    /// Every player's orders for a turn, in the order of their tribes,
    /// and where each looks, once all have given their word for it.
    pub fn take(&mut self, turn: u64) -> Option<(Vec<Command>, Vec<(Tribe, View)>)> {
        let gone = |tribe: usize| self.gone[tribe].is_some_and(|after| turn > after);
        let words = self.words.get(&(self.round, turn));
        let waiting = (0..self.players)
            .any(|tribe| !gone(tribe) && words.is_none_or(|words| words[tribe].is_none()));
        if waiting {
            return None;
        }
        let words = self.words.remove(&(self.round, turn)).unwrap_or_default();
        let mut commands = Vec::new();
        let mut views = Vec::new();
        // Every copy takes a leaver's tribe out on the same turn: the
        // first it gave no word for.
        for (tribe, &after) in Tribe::ALL.into_iter().zip(&self.gone) {
            if after.is_some_and(|after| turn == after + 1) {
                commands.push(Command::Leave { tribe });
            }
        }
        for word in words.into_iter().flatten() {
            let tribe = Tribe::ALL[word.tribe];
            commands.extend(
                word.orders
                    .iter()
                    .filter_map(|&(kind, a, b)| Command::from_packet(tribe, kind, a, b)),
            );
            if let Some(view) = word.view {
                views.push((tribe, view));
            }
        }
        Some((commands, views))
    }
}

/// Has the human players play their tribes in a world as it begins.
pub fn set_up(world: &mut World, net: &Net) {
    for tribe in net.tribes().skip(1) {
        if !world.tribes[tribe.index()].in_play {
            warn!("the level has no {tribe:?} tribe for a player");
        }
        pop_sim::players::play_by_human(world, tribe);
    }
    pop_sim::players::set_up(world, &net.setup);
}

/// Reads what one other player's computer sends. `tribe` is that
/// player's, for the host; for one that joined, what comes is from the
/// host, and with the host gone the game cannot go on.
fn listen(reader: BufReader<TcpStream>, tribe: Option<usize>, send: Sender<Heard>) {
    std::thread::spawn(move || {
        for line in reader.lines() {
            let Ok(line) = line else {
                break;
            };
            let heard = Word::from_line(&line).map(Heard::Word).or_else(|| {
                let value: serde_json::Value = serde_json::from_str(&line).ok()?;
                Some(Heard::Gone {
                    tribe: value["gone"].as_u64()? as usize,
                    after: Some(value["after"].as_u64()?),
                })
            });
            match heard {
                Some(heard) => {
                    if send.send(heard).is_err() {
                        return;
                    }
                }
                None => eprintln!("not understood from another player: {line}"),
            }
        }
        match tribe {
            Some(tribe) => {
                let _ = send.send(Heard::Gone { tribe, after: None });
            }
            None => eprintln!("the host is gone: the game cannot go on"),
        }
    });
}
