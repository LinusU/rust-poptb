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
//! host, `{"tribe": T, "level": L, "players": N}`; then, from each player
//! for each turn, `{"turn": N, "tribe": T, "orders": [[type, a, b], ...],
//! "view": [x, z, angle]}`.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use bevy::prelude::*;
use pop_sim::Command;
use pop_world::{Tribe, World, WorldPos};

use crate::game::View;

/// How many turns ahead of the one being played a player's orders are
/// given: time for them to reach the others.
const AHEAD: u64 = 3;

/// One player's word for a turn: its orders, and where it looks.
#[derive(Clone, Debug)]
struct Word {
    turn: u64,
    tribe: usize,
    orders: Vec<(u8, u32, u32)>,
    view: Option<View>,
}

impl Word {
    fn to_line(&self) -> String {
        let mut line = serde_json::json!({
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
            turn: value["turn"].as_u64()?,
            tribe: value["tribe"].as_u64()? as usize,
            orders,
            view,
        })
    }
}

/// What the host tells a player that joins.
pub struct Welcome {
    pub tribe: Tribe,
    pub level: u16,
    pub players: usize,
}

/// The game's link to the other players.
#[derive(Resource)]
pub struct Net {
    me: Tribe,
    players: usize,
    /// The other players' computers: for the host each that joined, with
    /// its tribe; for one that joined, the host.
    peers: Vec<(Option<usize>, Mutex<TcpStream>)>,
    host: bool,
    inbox: Mutex<Receiver<Word>>,
    /// Each turn's words so far, by tribe.
    words: BTreeMap<u64, Vec<Option<Word>>>,
    /// The next turn this player gives its word for.
    next: u64,
}

impl Net {
    /// Hosts a game of `players` on a port, and waits for the others to
    /// join: each is told its tribe (the second, the third, ...) and the
    /// level.
    pub fn host(port: u16, players: usize, level: u16) -> Result<Self, String> {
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
            let welcome = serde_json::json!({"tribe": tribe, "level": level, "players": players});
            writeln!(stream, "{welcome}").map_err(|e| e.to_string())?;
            listen(stream.try_clone().map_err(|e| e.to_string())?, send.clone());
            peers.push((Some(tribe), Mutex::new(stream)));
        }
        Ok(Self::new(Tribe::Blue, players, peers, true, inbox))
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
        listen_buffered(reader, send);
        let net = Self::new(
            tribe,
            welcome.players,
            vec![(None, Mutex::new(stream))],
            false,
            inbox,
        );
        Ok((net, welcome))
    }

    fn new(
        me: Tribe,
        players: usize,
        peers: Vec<(Option<usize>, Mutex<TcpStream>)>,
        host: bool,
        inbox: Receiver<Word>,
    ) -> Self {
        let mut net = Self {
            me,
            players,
            peers,
            host,
            inbox: Mutex::new(inbox),
            words: BTreeMap::new(),
            next: 0,
        };
        // Nobody gives orders for the first turns: they are played
        // while the first words are on their way.
        for turn in 0..AHEAD {
            for tribe in 0..players {
                net.keep(Word {
                    turn,
                    tribe,
                    orders: Vec::new(),
                    view: None,
                });
            }
        }
        net.next = AHEAD;
        net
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
            .entry(word.turn)
            .or_insert_with(|| vec![None; self.players]);
        let tribe = word.tribe;
        words[tribe] = Some(word);
    }

    fn send(&self, word: &Word, except: Option<usize>) {
        let line = word.to_line();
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
        let heard: Vec<Word> = match self.inbox.lock() {
            Ok(inbox) => inbox.try_iter().collect(),
            Err(_) => Vec::new(),
        };
        for word in heard {
            if self.host {
                self.send(&word, Some(word.tribe));
            }
            self.keep(word);
        }
    }

    /// Every player's orders for a turn, in the order of their tribes,
    /// and where each looks, once all have given their word for it.
    pub fn take(&mut self, turn: u64) -> Option<(Vec<Command>, Vec<(Tribe, View)>)> {
        let words = self.words.get(&turn)?;
        if words.iter().any(Option::is_none) {
            return None;
        }
        let words = self.words.remove(&turn)?;
        let mut commands = Vec::new();
        let mut views = Vec::new();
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
}

fn listen(stream: TcpStream, send: Sender<Word>) {
    listen_buffered(BufReader::new(stream), send);
}

fn listen_buffered(reader: BufReader<TcpStream>, send: Sender<Word>) {
    std::thread::spawn(move || {
        for line in reader.lines() {
            let Ok(line) = line else {
                break;
            };
            match Word::from_line(&line) {
                Some(word) => {
                    if send.send(word).is_err() {
                        break;
                    }
                }
                None => eprintln!("not understood from another player: {line}"),
            }
        }
        eprintln!("another player is gone");
    });
}
