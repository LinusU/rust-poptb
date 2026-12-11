//! Runs the original game in Drydock and records what
//! its simulation does, as ground truth for our own.
//!
//! ```text
//! pop-oracle record (--level N | --dat FILE --hdr FILE) [--turns T] [--out FILE]
//!                   [--commands FILE]
//! pop-oracle check [--level N]
//! ```
//!
//! `record` writes one JSON object per line: a header, then the state before
//! each turn (turn number, random seed, the tribes' records, the orders in use,
//! every thing in use). `check` compares the things of turn 0 with what our
//! level loader reads; without `--level` it goes through every level.
//!
//! `--commands` names a file of orders to give, one JSON object per line:
//! `{"turn": 40, "player": 0, "type": 110, "a": 130, "b": 3609661696}` puts
//! a command packet of that type and those two arguments in front of the
//! simulation as it runs turn 40, as if the player had clicked. See
//! `docs/original-engine.md` for the command types known so far.
//!
//! Common options: `--game DIR` (default `gamedata`), `--drydock BINARY`
//! (default: the `DRYDOCK` environment variable, then `drydock` on the
//! PATH) and `--cache DIR` (default `target/oracle`) for the checkpoint of
//! the level-select screen that every run starts from.
//!
//! The original always starts its first level here; another level is run by
//! mounting its files over those of level 1. `--dat` and `--hdr` do the same
//! with any pair of level files, such as a hand-made scenario.

mod drydock;
mod layout;
mod play;
mod steps;
mod tables;
mod turns;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use pop_assets::level::{Level, ThingKind};
use pop_assets::{Constants, GameDir};
use pop_world::{BuildingShapes, Rules, ThingClass, ThingId, Tribe, World, WorldPos};
use serde_json::{Value, json};

use drydock::{Drydock, Stop, encode_hex};
use layout::Thing;

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

/// Registry entries the installer would have made.
const INSTALL_REG: &str = include_str!("../install.reg");

/// From process start to the level-select screen of a new game: wait for
/// the main menu, click "New Game", click through the tutorial question,
/// then skip the intro film.
const BOOT_STEPS: &str = r#"[
    {"run": 16.0},
    {"mouse_rel": [0, -87]}, {"run": 0.5}, {"click_here": "left"}, {"run": 1.0},
    {"mouse_rel": [4, 234]}, {"run": 0.3}, {"click_here": "left"}, {"run": 6.0},
    {"key": "Escape"}, {"run": 4.0}
]"#;

struct Options {
    game: PathBuf,
    drydock: PathBuf,
    cache: PathBuf,
    level: Option<u16>,
    dat: Option<PathBuf>,
    hdr: Option<PathBuf>,
    turns: u32,
    out: Option<PathBuf>,
    commands: Option<PathBuf>,
    /// A tribe and a script it is to run in place of its own.
    script: Option<(u8, PathBuf)>,
    /// The level is played by the rules for several players.
    several: bool,
    /// Such a game begins with the opening phase.
    opening: bool,
    recording: Option<PathBuf>,
    show: usize,
    slot: Option<u32>,
}

/// An order for the original's simulation: the body of a command packet.
struct Command {
    turn: u32,
    player: u32,
    kind: u8,
    a: u32,
    b: u32,
}

fn read_commands(path: &Path) -> AnyResult<Vec<Command>> {
    let mut commands = Vec::new();
    for line in std::fs::read_to_string(path)?
        .lines()
        .filter(|line| !line.trim().is_empty())
    {
        let value: Value = serde_json::from_str(line)?;
        let field = |name: &str| -> AnyResult<u32> {
            let number = value[name]
                .as_u64()
                .ok_or_else(|| format!("command without {name}: {line}"))?;
            Ok(u32::try_from(number)?)
        };
        commands.push(Command {
            turn: field("turn")?,
            player: field("player")?,
            kind: u8::try_from(field("type")?)?,
            a: field("a")?,
            b: field("b")?,
        });
    }
    Ok(commands)
}

fn main() -> AnyResult<()> {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let mut options = Options {
        game: "gamedata".into(),
        drydock: std::env::var_os("DRYDOCK")
            .unwrap_or_else(|| "drydock".into())
            .into(),
        cache: "target/oracle".into(),
        level: None,
        dat: None,
        hdr: None,
        turns: 100,
        out: None,
        commands: None,
        script: None,
        several: false,
        opening: false,
        recording: None,
        show: 10,
        slot: None,
    };
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--game" => options.game = value()?.into(),
            "--drydock" => options.drydock = value()?.into(),
            "--cache" => options.cache = value()?.into(),
            "--level" => options.level = Some(value()?.parse()?),
            "--dat" => options.dat = Some(value()?.into()),
            "--hdr" => options.hdr = Some(value()?.into()),
            "--turns" => options.turns = value()?.parse()?,
            "--out" => options.out = Some(value()?.into()),
            "--commands" => options.commands = Some(value()?.into()),
            "--several" => options.several = true,
            "--opening" => {
                options.several = true;
                options.opening = true;
            }
            "--script" => {
                let given = value()?;
                let (tribe, path) = given.split_once(':').ok_or("--script is TRIBE:FILE")?;
                options.script = Some((tribe.parse()?, path.into()));
            }
            "--recording" => options.recording = Some(value()?.into()),
            "--show" => options.show = value()?.parse()?,
            "--slot" => options.slot = Some(value()?.parse()?),
            other => return Err(format!("unknown option {other}").into()),
        }
    }
    let game = GameDir::open(&options.game)?;
    match command.as_str() {
        "record" => record(&game, &options),
        "check" => check(&game, &options),
        "steps" => {
            let recording = options
                .recording
                .as_deref()
                .ok_or("steps needs --recording")?;
            steps::steps(&game, recording, options.show)
        }
        "turns" => {
            let recording = options
                .recording
                .as_deref()
                .ok_or("turns needs --recording")?;
            let commands = match &options.commands {
                Some(path) => read_commands(path)?,
                None => Vec::new(),
            };
            turns::turns(&game, recording, &commands, options.show, options.slot)
        }
        "tables" => tables::tables(&options.game),
        "play" => {
            let recording = options
                .recording
                .as_deref()
                .ok_or("play needs --recording")?;
            let commands = match &options.commands {
                Some(path) => read_commands(path)?,
                None => Vec::new(),
            };
            play::play(&game, recording, &commands, options.slot)
        }
        _ => {
            eprintln!(
                "usage: pop-oracle record (--level N | --dat FILE --hdr FILE) [--turns T] [--out FILE] [--script TRIBE:FILE] [--several] [--opening]"
            );
            eprintln!("       pop-oracle check [--level N]");
            eprintln!("       pop-oracle steps --recording FILE [--show N]");
            eprintln!(
                "       pop-oracle turns --recording FILE [--commands FILE] [--show N] [--slot N]"
            );
            eprintln!("       pop-oracle tables");
            eprintln!("       pop-oracle play --recording FILE [--commands FILE] [--slot N]");
            std::process::exit(2);
        }
    }
}

/// Opens the level a recording was made of: for several players where it
/// says so, as many as the level is for.
fn open_level(level: &Level, shapes: &BuildingShapes, rules: Rules, header: &Value) -> World {
    let humans = if header["several"] == true {
        level.header.num_players as usize
    } else {
        1
    };
    World::from_level_for(level, shapes, rules, humans)
}

/// Sets or clears the original's flag for a game of several players.
fn set_several(drydock: &mut Drydock, on: bool) -> AnyResult<()> {
    let flags = drydock.read_u32(layout::GAME_FLAGS)?;
    let flags = if on {
        flags | layout::SEVERAL
    } else {
        flags & !layout::SEVERAL
    };
    drydock.write(layout::GAME_FLAGS, &flags.to_le_bytes())
}

/// A session of the original, stopped before the first turn of a level.
struct Session {
    /// The turns go by the rules for several players.
    several: bool,
    drydock: Drydock,
    turn: u32,
    /// The things that took their turn in the turn last run, in order:
    /// the slot, and the seed as it was when the thing's turn began.
    turns_taken: Vec<(u32, u32, u32)>,
}

impl Session {
    /// `maps` are Drydock mounts (`GUEST=HOST`) placed over the game's files.
    fn start(game: &GameDir, options: &Options, maps: Vec<String>) -> AnyResult<Self> {
        std::fs::create_dir_all(&options.cache)?;
        let cache = options.cache.canonicalize()?;
        let reg = cache.join("install.reg");
        std::fs::write(&reg, INSTALL_REG)?;
        let checkpoint = cache.join("level-select.ddck");

        let mut drydock = Drydock::start(&options.drydock)?;
        let root = game.root().canonicalize()?;
        let open = |drydock: &mut Drydock, maps: Vec<String>| -> AnyResult<()> {
            drydock.call(
                "open",
                json!({"exe": layout::EXE, "root": root, "reg": [reg], "audio": "discard", "map": maps}),
            )?;
            let state = drydock.call("state", json!({}))?;
            let hash = state["modules"]
                .as_array()
                .and_then(|modules| modules.iter().find(|m| m["name"] == layout::EXE))
                .map(|m| m["sha256"].clone());
            if hash != Some(Value::from(layout::EXE_SHA256)) {
                return Err(format!(
                    "{} is not the build the oracle's addresses are for (GOG 1.02)",
                    layout::EXE
                )
                .into());
            }
            Ok(())
        };

        if !checkpoint.exists() {
            eprintln!("booting the original to its level-select screen (once)...");
            open(&mut drydock, Vec::new())?;
            let steps: Value = serde_json::from_str(BOOT_STEPS)?;
            for step in steps.as_array().into_iter().flatten() {
                drydock.step(step.clone())?;
            }
            drydock.call(
                "checkpoint.save",
                json!({"path": checkpoint, "label": "level select"}),
            )?;
        }

        open(&mut drydock, maps)?;
        drydock.call("checkpoint.load", json!({"path": checkpoint}))?;
        drydock.step(json!({"key": "Return"}))?;
        drydock.call("breakpoint.add", json!({"addr": layout::TURN_LOOP}))?;
        if options.several {
            // No teams were made, which no set-up screen left unsaid.
            drydock.write(layout::TEAMS, &[1; 4])?;
            for addr in layout::SET_UP {
                drydock.call("breakpoint.add", json!({"addr": addr}))?;
            }
        }
        if options.opening {
            for addr in layout::OPENING_STARTS {
                drydock.call("breakpoint.add", json!({"addr": addr}))?;
            }
        }
        // Where the set-up function running with the flag returns to.
        let mut back = None;
        loop {
            match drydock.run(60.0)? {
                Stop::Breakpoint(layout::TURN_LOOP) => break,
                // Where the level's load asks whether to begin the
                // opening phase, and where it has.
                Stop::Breakpoint(at)
                    if options.opening && layout::OPENING_STARTS.contains(&at) =>
                {
                    let begins = at == layout::OPENING_STARTS[0];
                    set_several(&mut drydock, begins)?;
                    if begins {
                        let flags = drydock.read_u32(layout::HEADER_FLAGS)?;
                        let flags = flags | layout::HEADER_OPENING;
                        drydock.write(layout::HEADER_FLAGS, &flags.to_le_bytes())?;
                    }
                    drydock.step_instruction()?;
                }
                Stop::Breakpoint(at) if options.several => {
                    if back == Some(at) {
                        set_several(&mut drydock, false)?;
                        drydock.call("breakpoint.remove", json!({"addr": at}))?;
                        back = None;
                        // Not stepped past: what is there may be the
                        // call of the next.
                        continue;
                    } else {
                        eprintln!("setting up at {at:#x}");
                        set_several(&mut drydock, true)?;
                        let esp = drydock.register("esp")?;
                        let to = drydock.read_u32(esp)?;
                        drydock.call("breakpoint.add", json!({"addr": to}))?;
                        back = Some(to);
                        // No host has chosen what the tribes have: each
                        // is given all the level has, as ours are.
                        if at == layout::SPELL_SET_UP {
                            let all = drydock.read(layout::LEVEL_CHOICES, 8)?;
                            for tribe in 0..4 {
                                let at = layout::TRIBE_CHOICES + tribe * layout::TRIBE_CHOICES_SIZE;
                                drydock.write(at, &all)?;
                            }
                        }
                    }
                    drydock.step_instruction()?;
                }
                other => return Err(format!("the level did not start: {other:?}").into()),
            }
        }
        if options.opening {
            for addr in layout::OPENING_STARTS {
                drydock.call("breakpoint.remove", json!({"addr": addr}))?;
            }
        }
        if options.several {
            for addr in layout::SET_UP {
                drydock.call("breakpoint.remove", json!({"addr": addr}))?;
            }
        }
        let turn = drydock.read_u32(layout::GAME_TURN)?;
        if turn != 0 {
            return Err(format!("expected to stop before turn 0, got turn {turn}").into());
        }
        // No hint is to pause the game.
        drydock.write(layout::HINTS_SHOWN, &u32::MAX.to_le_bytes())?;
        drydock.call("breakpoint.add", json!({"addr": layout::THING_TURN}))?;
        // The turns are given the flag only once the players' packets
        // are exchanged, which with no other player there would wait.
        if options.several {
            drydock.call("breakpoint.add", json!({"addr": layout::AFTER_EXCHANGE}))?;
            drydock.call("breakpoint.add", json!({"addr": layout::TURNS_RUN}))?;
        }
        Ok(Self {
            several: options.several,
            drydock,
            turn,
            turns_taken: Vec::new(),
        })
    }

    /// Runs until the next turn is about to start, giving `commands` to
    /// the turn that runs meanwhile.
    fn next_turn(&mut self, commands: &[&Command]) -> AnyResult<()> {
        let mut pending = !commands.is_empty();
        self.turns_taken.clear();
        if pending && !self.several {
            self.drydock
                .call("breakpoint.add", json!({"addr": layout::AFTER_EXCHANGE}))?;
        }
        loop {
            self.drydock.step_instruction()?;
            match self.drydock.run(60.0)? {
                Stop::Breakpoint(layout::AFTER_EXCHANGE) => {
                    // Only a pass whose exchange succeeded runs a turn.
                    let runs = self.drydock.register("eax")? & 0xff != 0;
                    if self.several && runs {
                        set_several(&mut self.drydock, true)?;
                    }
                    if pending && runs {
                        for command in commands {
                            let mut body = Vec::with_capacity(10);
                            body.extend(command.a.to_le_bytes());
                            body.extend(command.b.to_le_bytes());
                            body.extend([command.kind, 0]);
                            let packet = layout::PACKETS + layout::PACKET_SIZE * command.player;
                            self.drydock.write(packet + 4, &body)?;
                        }
                        pending = false;
                        if !self.several {
                            self.drydock.call(
                                "breakpoint.remove",
                                json!({"addr": layout::AFTER_EXCHANGE}),
                            )?;
                        }
                    }
                    continue;
                }
                Stop::Breakpoint(layout::THING_TURN) => {
                    let thing = self.drydock.register("esi")?;
                    let slot = (thing - layout::THINGS) / layout::THING_SIZE as u32;
                    let seed = self.seed()?;
                    let sound_seed = self.drydock.read_u32(layout::SOUND_SEED)?;
                    self.turns_taken.push((slot, seed, sound_seed));
                    continue;
                }
                Stop::Breakpoint(layout::TURNS_RUN) => {
                    set_several(&mut self.drydock, false)?;
                    continue;
                }
                Stop::Breakpoint(_) => {}
                other => return Err(format!("the turn loop stopped: {other:?}").into()),
            }
            let turn = self.drydock.read_u32(layout::GAME_TURN)?;
            if turn != self.turn {
                self.turn = turn;
                self.close_window()?;
                return Ok(());
            }
        }
    }

    /// Closes a window a message opened, as a player would at once, so
    /// that the game is not paused.
    fn close_window(&mut self) -> AnyResult<()> {
        let window = self.drydock.read(layout::WINDOW, 1)?[0];
        if window == 2 || window == 3 {
            self.drydock.write(layout::WINDOW, &[0])?;
        }
        let flags = self.drydock.read_u32(layout::GAME_FLAGS)?;
        if flags & layout::PAUSED != 0 {
            self.drydock
                .write(layout::GAME_FLAGS, &(flags & !layout::PAUSED).to_le_bytes())?;
        }
        Ok(())
    }

    fn seed(&mut self) -> AnyResult<u32> {
        self.drydock.read_u32(layout::RNG_SEED)
    }

    fn tribes(&mut self) -> AnyResult<Vec<u8>> {
        self.drydock
            .read(layout::TRIBES, layout::TRIBE_SIZE * layout::TRIBE_COUNT)
    }

    fn spells(&mut self) -> AnyResult<Vec<u8>> {
        self.drydock
            .read(layout::SPELLS, layout::SPELLS_SIZE * layout::TRIBE_COUNT)
    }

    /// Each tribe's computer player: its attributes and its script's own
    /// variables.
    fn computers(&mut self) -> AnyResult<Value> {
        let attributes = self.drydock.read(
            layout::ATTRIBUTES,
            layout::ATTRIBUTES_SIZE * layout::TRIBE_COUNT,
        )?;
        let mut computers = Vec::new();
        for (tribe, attributes) in attributes.chunks_exact(layout::ATTRIBUTES_SIZE).enumerate() {
            let at = layout::SCRIPTS + layout::SCRIPT_SIZE * tribe as u32;
            let variables = self
                .drydock
                .read(at + layout::SCRIPT_VARIABLES, layout::SCRIPT_VARIABLES_SIZE)?;
            computers.push(json!({
                "attributes": encode_hex(attributes), "variables": encode_hex(&variables),
            }));
        }
        Ok(Value::Array(computers))
    }

    fn orders(&mut self) -> AnyResult<Vec<u8>> {
        self.drydock
            .read(layout::ORDERS, layout::ORDER_SIZE * layout::ORDER_SLOTS)
    }

    /// The routes that are walked, and what decides the slot of the next
    /// and who shares which.
    fn routes(&mut self) -> AnyResult<Value> {
        let table = self
            .drydock
            .read(layout::ROUTES, layout::ROUTE_SIZE * layout::ROUTE_SLOTS)?;
        let walked: Vec<Value> = table
            .chunks_exact(layout::ROUTE_SIZE)
            .enumerate()
            .filter(|(_, raw)| raw[0] != 0 || raw[1] != 0)
            .map(|(index, raw)| json!({"slot": index + 1, "raw": encode_hex(raw)}))
            .collect();
        let counts = self.drydock.read(layout::ROUTE_COUNTS, 6)?;
        let count = |at: usize| u16::from_le_bytes([counts[at], counts[at + 1]]);
        let searches = self.drydock.read(layout::ROUTE_SEARCHES, 8)?;
        let searches: Vec<u16> = searches
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let dead_ends = self.drydock.read(
            layout::DEAD_ENDS_AT,
            layout::DEAD_END_SIZE * layout::DEAD_ENDS,
        )?;
        Ok(json!({
            "walked": walked, "last_made": count(0), "last_taken": count(2),
            "in_use": count(4), "searches": searches, "dead_ends": encode_hex(&dead_ends),
        }))
    }

    /// The slot of whom the path routines last worked for.
    fn walker(&mut self) -> AnyResult<Value> {
        let at = self.drydock.read_u32(layout::LAST_WALKER)?;
        let slot = at
            .checked_sub(layout::THINGS)
            .map(|offset| (offset / layout::THING_SIZE as u32) as usize)
            .filter(|&slot| slot < layout::THING_SLOTS);
        Ok(json!(slot))
    }

    /// The searches for wood that are in use, each with the places on
    /// its list in order: five bytes a place, its block, how far it is,
    /// and its flags.
    fn wood(&mut self) -> AnyResult<Value> {
        let counts = self.drydock.read(layout::WOOD_COUNTS, 12 * 4)?;
        let counts: Vec<i32> = counts
            .chunks_exact(4)
            .map(|raw| i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
            .collect();
        let searches = self.drydock.read(
            layout::WOOD_SEARCHES,
            layout::WOOD_SEARCH_SIZE * layout::WOOD_SEARCH_COUNT,
        )?;
        let in_use: Vec<(usize, &[u8])> = searches
            .chunks_exact(layout::WOOD_SEARCH_SIZE)
            .enumerate()
            .filter(|(_, raw)| raw[3] & 1 != 0)
            .collect();
        let places = if in_use.is_empty() {
            Vec::new()
        } else {
            self.drydock.read(
                layout::WOOD_PLACES,
                layout::WOOD_PLACE_SIZE * layout::WOOD_PLACE_COUNT,
            )?
        };
        let mut recorded = Vec::new();
        for (slot, raw) in in_use {
            let mut list = Vec::new();
            let mut next = u32::from_le_bytes([raw[0x14], raw[0x15], raw[0x16], raw[0x17]]);
            // (The count is only so that a broken list ends.)
            for _ in 0..layout::WOOD_PLACE_COUNT {
                let Some(at) = next.checked_sub(layout::WOOD_PLACES).map(|at| at as usize) else {
                    break;
                };
                let Some(place) = places.get(at..at + layout::WOOD_PLACE_SIZE) else {
                    break;
                };
                list.extend_from_slice(&place[..5]);
                next = u32::from_le_bytes([place[10], place[11], place[12], place[13]]);
            }
            recorded.push(json!({
                "slot": slot, "raw": encode_hex(raw), "places": encode_hex(&list),
            }));
        }
        Ok(json!({"counts": counts, "searches": recorded}))
    }

    /// The height of every grid point (`u16` each), how every cell is
    /// folded (a byte each), and which tribes may build on every cell (a
    /// byte each, the high four bits of its `0x0f`).
    fn land(&mut self) -> AnyResult<(Vec<u8>, Vec<u8>, Vec<u8>)> {
        let cells = self
            .drydock
            .read(layout::CELLS, layout::CELL_SIZE * layout::CELL_COUNT)?;
        let cells = cells.chunks_exact(layout::CELL_SIZE);
        let heights = cells.clone().flat_map(|cell| [cell[4], cell[5]]).collect();
        let folds = cells.clone().map(|cell| cell[0] & 1).collect();
        let builders = cells.map(|cell| cell[0xf] >> 4).collect();
        Ok((heights, folds, builders))
    }

    /// The slots that will be given out next, and those waiting to be
    /// free: what decides the slot of a new thing.
    fn pools(&mut self, table: &[u8]) -> AnyResult<Value> {
        // The most slots a turn could want from one pool.
        const MOST: usize = 400;
        let mut chain = |head: u32| -> AnyResult<Vec<usize>> {
            let mut slots = Vec::new();
            let mut at = self.drydock.read_u32(head)?;
            while at != 0 && slots.len() < MOST {
                let slot = ((at - layout::THINGS) / layout::THING_SIZE as u32) as usize;
                slots.push(slot);
                let next = slot * layout::THING_SIZE + 4;
                at = u32::from_le_bytes(table[next..next + 4].try_into()?);
            }
            Ok(slots)
        };
        let high = chain(layout::FREE_HIGH)?;
        let low = chain(layout::FREE_LOW)?;
        let leaving: Vec<[usize; 2]> = chain(layout::LEAVING)?
            .into_iter()
            .map(|slot| [slot, table[slot * layout::THING_SIZE + 0x2e] as usize])
            .collect();
        let made = self.drydock.read(layout::MADE, layout::MADE_TYPES)?;
        let trees = self.drydock.read(layout::TREES_MADE, 1)?[0];
        Ok(json!({
            "free_high": high, "free_low": low, "leaving": leaving,
            "made": made, "trees": trees,
        }))
    }

    fn things(&mut self) -> AnyResult<Vec<u8>> {
        self.drydock
            .read(layout::THINGS, layout::THING_SIZE * layout::THING_SLOTS)
    }
}

/// A mount that puts `host` where the original looks for a file of level 1.
fn level_1_map(extension: &str, host: &Path) -> AnyResult<String> {
    Ok(format!(
        "C:\\GAME\\levels\\levl2001.{extension}={}",
        host.canonicalize()?.display()
    ))
}

/// Mounts that put `level`'s files where the original looks for level 1.
fn level_maps(game: &GameDir, level: u16) -> AnyResult<Vec<String>> {
    let mut maps = Vec::new();
    if level == 1 {
        return Ok(maps);
    }
    for extension in ["dat", "hdr", "ver", "inf"] {
        let rel = format!("levels/levl2{level:03}.{extension}");
        if game.exists(&rel) {
            maps.push(level_1_map(extension, game.path(&rel)?)?);
        }
    }
    Ok(maps)
}

fn record(game: &GameDir, options: &Options) -> AnyResult<()> {
    let (maps, level) = match (options.level, &options.dat, &options.hdr) {
        (Some(level), None, None) => (level_maps(game, level)?, json!(level)),
        (None, Some(dat), Some(hdr)) => (
            vec![level_1_map("dat", dat)?, level_1_map("hdr", hdr)?],
            json!(dat.display().to_string()),
        ),
        _ => return Err("record needs either --level or both --dat and --hdr".into()),
    };
    let mut out: Box<dyn Write> = match &options.out {
        Some(path) => Box::new(std::io::BufWriter::new(std::fs::File::create(path)?)),
        None => Box::new(std::io::stdout().lock()),
    };
    let commands = match &options.commands {
        Some(path) => read_commands(path)?,
        None => Vec::new(),
    };
    let mut session = Session::start(game, options, maps)?;
    let mut header = json!({"exe": layout::EXE, "exe_sha256": layout::EXE_SHA256, "level": level, "thing_size": layout::THING_SIZE});
    if options.several {
        header["several"] = true.into();
        if options.opening {
            header["opening"] = true.into();
        }
    }
    if let Some((tribe, path)) = &options.script {
        // The tokens and values the file begins with, over those the
        // original loaded for the tribe.
        let mut script = std::fs::read(path)?;
        script.resize(layout::SCRIPT_VARIABLES as usize, 0);
        let at = layout::SCRIPTS + layout::SCRIPT_SIZE * *tribe as u32;
        session.drydock.write(at, &script)?;
        header["script"] = json!({"tribe": tribe, "data": encode_hex(&script)});
    }
    writeln!(out, "{header}")?;
    let mut land_before = None;
    for _ in 0..=options.turns {
        let table = session.things()?;
        let things: Vec<Value> = Thing::in_table(&table)
            .map(|thing| {
                let (x, z, y) = thing.position();
                json!({
                    "slot": thing.slot, "type": thing.kind(), "model": thing.model(),
                    "owner": thing.owner(), "state": thing.state(), "angle": thing.angle(),
                    "x": x, "z": z, "y": y, "raw": encode_hex(thing.raw),
                })
            })
            .collect();
        let tribes = session.tribes()?;
        let tribes: Vec<String> = tribes
            .chunks_exact(layout::TRIBE_SIZE)
            .map(encode_hex)
            .collect();
        let spells: Vec<String> = session
            .spells()?
            .chunks_exact(layout::SPELLS_SIZE)
            .map(encode_hex)
            .collect();
        let orders = session.orders()?;
        let orders: Vec<Value> = orders
            .chunks_exact(layout::ORDER_SIZE)
            .enumerate()
            .filter(|(_, raw)| raw.iter().any(|&byte| byte != 0))
            .map(|(slot, raw)| json!({"slot": slot, "raw": encode_hex(raw)}))
            .collect();
        let mut row = json!({
            "turn": session.turn, "seed": session.seed()?, "tribes": tribes, "spells": spells,
            "orders": orders, "computers": session.computers()?,
            "things": things, "pools": session.pools(&table)?, "routes": session.routes()?,
            "wood": session.wood()?, "walker": session.walker()?,
            "wild_zones": encode_hex(&session.drydock.read(layout::WILD_ZONES, 64)?),
        });
        // The land is big and seldom changes, so it is only written when it has.
        let land = session.land()?;
        if land_before.as_ref() != Some(&land) {
            row["land"] = json!({
                "heights": encode_hex(&land.0), "folds": encode_hex(&land.1),
                "builders": encode_hex(&land.2),
            });
            land_before = Some(land);
        }
        let now: Vec<&Command> = commands.iter().filter(|c| c.turn == session.turn).collect();
        session.next_turn(&now)?;
        // What the turn that starts from this row then did.
        let taken: Vec<[u32; 3]> = session
            .turns_taken
            .iter()
            .map(|&(slot, seed, sound_seed)| [slot, seed, sound_seed])
            .collect();
        row["turns_taken"] = json!(taken);
        writeln!(out, "{row}")?;
    }
    Ok(())
}

fn check(game: &GameDir, options: &Options) -> AnyResult<()> {
    let levels = match options.level {
        Some(level) => vec![level],
        None => Level::available(game),
    };
    let shapes = BuildingShapes::load(game)?;
    for number in levels {
        if let Err(error) = check_level(game, options, &shapes, number) {
            println!("level {number:2} failed: {error}");
        }
    }
    Ok(())
}

fn check_level(
    game: &GameDir,
    options: &Options,
    shapes: &BuildingShapes,
    number: u16,
) -> AnyResult<()> {
    let level = Level::load(game, number)?;
    let mut session = Session::start(game, options, level_maps(game, number)?)?;
    let table = session.things()?;

    // Things of the original by what a level file can say about them.
    let mut original: HashMap<(u8, u8, i8, u16, u16), Vec<usize>> = HashMap::new();
    let mut original_count = 0;
    for thing in Thing::in_table(&table) {
        let (x, z, _) = thing.position();
        original
            .entry((thing.kind(), thing.model(), thing.owner(), x, z))
            .or_default()
            .push(thing.slot);
        original_count += 1;
    }

    let mut unmatched = Vec::new();
    let mut moved = 0;
    let mut placed = 0;
    for thing in &level.things {
        // A building stands where its model and footprint put it. Which
        // look a hut has is random, so any of them will do here.
        if thing.kind == ThingKind::Building {
            let ours = pop_world::Thing::from_level(thing, ThingId(0));
            let found = ours.and_then(|ours| {
                let ThingClass::Building(kind) = ours.class else {
                    return None;
                };
                let tribe = ours.tribe.map_or(0, Tribe::index);
                (0..pop_world::building::HUT_LOOKS as u8).find(|&look| {
                    let at = WorldPos::new(thing.pos_x, thing.pos_z);
                    shapes
                        .position(kind, tribe, look, at, ours.angle)
                        .is_some_and(|pos| {
                            let key =
                                (u8::from(thing.kind), thing.model, thing.owner, pos.x, pos.z);
                            original.get_mut(&key).and_then(Vec::pop).is_some()
                        })
                })
            });
            match found {
                Some(_) => placed += 1,
                None => unmatched.push(thing),
            }
            continue;
        }
        // A vehicle is set up as one made is, and moved so: compared
        // below where ours ends up.
        if thing.kind == ThingKind::Vehicle {
            continue;
        }
        // The game does not load the add-ons of a level file; it makes its
        // own, which are compared below.
        if thing.kind == ThingKind::General && thing.model == pop_world::building::ADD_ON {
            moved += 1;
            continue;
        }
        let key = (
            u8::from(thing.kind),
            thing.model,
            thing.owner,
            thing.pos_x,
            thing.pos_z,
        );
        if original.get_mut(&key).and_then(Vec::pop).is_none() {
            unmatched.push(thing);
        }
    }
    let seed = session.seed()?;
    let exe = pop_assets::executable::Executable::load(game)?;
    let mut constants = Constants::load(game)?;
    constants.fill_in(&exe);
    let mut rules = Rules::from_constants(&constants);
    rules.take_executable(&exe);
    rules.take_animations(&pop_assets::anim::Animations::load(game)?);
    let mut ours = World::from_level(&level, shapes, rules);
    pop_sim::atlantis::sink_loaded(&mut ours);
    pop_sim::vehicles::set_up_loaded(&mut ours);
    pop_sim::prison::hold_loaded(&mut ours);
    for thing in ours.things() {
        let ThingClass::Vehicle(_) = thing.class else {
            continue;
        };
        let owner = thing.tribe.map_or(-1, |tribe| tribe.index() as i8);
        // Which of a boat's or a balloon's models it is is not kept.
        let found = (1..=4).find_map(|model| {
            let key = (4, model, owner, thing.pos.x, thing.pos.z);
            original.get_mut(&key).and_then(Vec::pop)
        });
        match found {
            Some(_) => placed += 1,
            None => println!(
                "    vehicle not where the original has it: {:?} owner {owner} at {:x},{:x}",
                thing.class, thing.pos.x, thing.pos.z
            ),
        }
    }
    let mut made = 0;
    let mut made_astray = 0;
    for thing in ours.things() {
        // The things our loader makes that are not in the file.
        let ThingClass::Marker(6, model) = thing.class else {
            continue;
        };
        if model != pop_world::building::ADD_ON && model != pop_world::DISCOVERY_MARKER {
            continue;
        }
        let owner = thing.tribe.map_or(-1, |tribe| tribe.index() as i8);
        match original
            .get_mut(&(6, model, owner, thing.pos.x, thing.pos.z))
            .and_then(Vec::pop)
        {
            Some(_) => made += 1,
            None => made_astray += 1,
        }
    }
    // Whether each of our things has the slot the original gave it, and
    // the age it started with there.
    let ours_count = ours.things().count();
    let mut same_slot = 0;
    let mut same_age = 0;
    let mut same_height = 0;
    let mut shown = 0;
    for thing in ours.things() {
        let slot = thing.id.0 as usize;
        let theirs = Thing {
            slot,
            raw: &table[slot * layout::THING_SIZE..(slot + 1) * layout::THING_SIZE],
        };
        let (x, z, height) = theirs.position();
        let owner = thing.tribe.map_or(-1, |tribe| tribe.index() as i8);
        if (theirs.kind(), theirs.owner(), x, z)
            == (thing.class.type_number(), owner, thing.pos.x, thing.pos.z)
        {
            same_slot += 1;
            same_age += (theirs.raw[0x2e] == thing.age) as usize;
            let same = height as i16 == thing.height;
            same_height += same as usize;
            if !same && shown < 6 {
                shown += 1;
                println!(
                    "          {:?} at {x},{z}: height ours {} original {}",
                    thing.class, thing.height, height as i16
                );
            }
        }
    }
    // Whether people start out doing what the original has them doing.
    let orders = session.orders()?;
    let mut people = 0;
    let mut same_start = 0;
    for thing in ours.things().filter(|thing| thing.person.is_some()) {
        let slot = thing.id.0 as usize;
        let raw = &table[slot * layout::THING_SIZE..(slot + 1) * layout::THING_SIZE];
        let order = |at: usize| {
            orders
                .get(at * layout::ORDER_SIZE..(at + 1) * layout::ORDER_SIZE)
                .map(<[u8]>::to_vec)
        };
        let Some(theirs) = turns::Raw(raw).thing_under(thing.id.0, order) else {
            continue;
        };
        people += 1;
        if (theirs.person, theirs.motion, theirs.angle) == (thing.person, thing.motion, thing.angle)
        {
            same_start += 1;
        } else if shown < 8 {
            shown += 1;
            println!(
                "          {:?} in slot {slot} starts out\n            ours     {:?} {:?}\n            original {:?} {:?}",
                thing.class, thing.person, thing.motion, theirs.person, theirs.motion
            );
        }
    }
    println!("          people: {same_start} of {people} start out the same");
    // Whether the things sharing a cell are in the original's order: each
    // of the original's things names the next in its cell.
    let mut shared = 0;
    let mut same_next = 0;
    for thing in ours.things().filter(|thing| !thing.dormant) {
        let (cx, cz) = thing.pos.cell();
        let mut cell = ours.things.in_cell(cx, cz).skip_while(|&id| id != thing.id);
        let next = cell.nth(1).map_or(0, |id| id.0);
        let there = ours.things.in_cell(cx, cz).count();
        if there > 1 {
            shared += 1;
            let slot = thing.id.0 as usize;
            let raw = &table[slot * layout::THING_SIZE..(slot + 1) * layout::THING_SIZE];
            same_next += (u16::from_le_bytes([raw[0x20], raw[0x21]]) as u32 == next) as usize;
        }
    }
    println!(
        "          cells: {shared} things share a cell, {same_next} with the same thing after them there"
    );
    let left: usize = original.values().map(Vec::len).sum();
    println!(
        "          slots: {same_slot} of our {ours_count} things are where the original has them, {same_age} with the same age, {same_height} at the same height"
    );
    println!(
        "level {number:3} {:24} ours {:4}  original {original_count:4}  seed {seed:08x} {}  \
         same place {:4}  buildings {placed:3}  made by the loader {made:2} (astray {made_astray})  \
         not in original {:2}  only in original {:3}",
        level.header.name,
        level.things.len(),
        if ours.random.seed == seed {
            "same".to_string()
        } else {
            format!("ours {:08x}", ours.random.seed)
        },
        level.things.len() - moved - placed - unmatched.len(),
        unmatched.len(),
        left,
    );
    for thing in unmatched {
        println!(
            "    not in original: #{} {:?} model {} owner {} at {:04x},{:04x}",
            thing.index, thing.kind, thing.model, thing.owner, thing.pos_x, thing.pos_z
        );
    }
    Ok(())
}

/// Gives the world the script a recording was made with in place of a
/// tribe's own, if it was.
fn use_script(world: &mut World, header: &Value) -> AnyResult<()> {
    let Some(tribe) = header["script"]["tribe"].as_u64() else {
        return Ok(());
    };
    let data = header["script"]["data"].as_str().ok_or("a script with no data")?;
    let script = pop_assets::level::Script::parse(&drydock::decode_hex(data)?);
    world.scripts[tribe as usize] = Some(pop_world::computer::Computer::script(&script));
    Ok(())
}
