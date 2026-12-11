//! Runs the simulation.

use std::path::Path;

use bevy::prelude::*;
use pop_render::GameWorld;
use pop_sim::Command;
use pop_world::{Tribe, WorldPos};

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(pop_sim::TICKS_PER_SECOND as f64))
            .init_resource::<Orders>()
            .init_resource::<Played>()
            .init_resource::<Looking>()
            .add_systems(Update, look)
            .add_systems(FixedUpdate, run_turn);
    }
}

/// Orders given since the last turn, to be carried out on the next.
#[derive(Resource, Default)]
pub struct Orders(pub Vec<Command>);

/// Where the player looks: the place, and the way (as the simulation
/// measures angles). Idle builders turn to face it, so it is part of
/// what a game plays by, although no order carries it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct View {
    pub at: WorldPos,
    pub angle: i32,
}

/// Where the camera has the player look now, once it is placed.
#[derive(Resource, Default)]
pub struct Looking(pub Option<View>);

/// Orders, and where the player looked, each from a turn on.
#[derive(Clone, Default)]
pub struct Log {
    pub orders: Vec<(u64, Command)>,
    pub views: Vec<(u64, Tribe, View)>,
}

impl Log {
    pub fn clear(&mut self) {
        self.orders.clear();
        self.views.clear();
    }
}

/// Every order given so far in the level, and every change of where the
/// player looked, with the turn of each. With the level's number that is
/// all a saved game needs: the simulation always plays the same way from
/// the same orders.
#[derive(Resource, Default)]
pub struct Played(pub Log);

/// Orders to give on set turns, as from `--commands`, and where the
/// player is to look from set turns.
#[derive(Resource, Default)]
pub struct Script(Log);

impl Script {
    /// Reads a file of the original's command packets, one to a line. The
    /// ones the simulation does not understand yet are left out, with a
    /// warning. A line that names a level (as a saved game begins with)
    /// is passed over; one with a turn and a view, `[x, z, angle]`, says
    /// where the player looks from that turn on.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut script = Log::default();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let packet: serde_json::Value =
                serde_json::from_str(line).map_err(|e| format!("{}: {e}", path.display()))?;
            if packet.get("level").is_some() {
                continue;
            }
            let field = |name: &str| packet[name].as_u64();
            if let Some(view) = packet.get("view") {
                let number = |at: usize| view[at].as_i64();
                let (Some(turn), Some(x), Some(z), Some(angle)) =
                    (field("turn"), number(0), number(1), number(2))
                else {
                    return Err(format!("{}: not a view: {line}", path.display()));
                };
                let tribe = Tribe::ALL
                    .get(field("player").unwrap_or(0) as usize)
                    .copied()
                    .ok_or_else(|| format!("{}: no such player: {line}", path.display()))?;
                script.views.push((
                    turn,
                    tribe,
                    View {
                        at: WorldPos::new(x as u16, z as u16),
                        angle: angle as i32,
                    },
                ));
                continue;
            }
            let (Some(turn), Some(kind), Some(a), Some(b)) =
                (field("turn"), field("type"), field("a"), field("b"))
            else {
                return Err(format!("{}: not a command packet: {line}", path.display()));
            };
            let player = Tribe::ALL
                .get(field("player").unwrap_or(0) as usize)
                .copied()
                .ok_or_else(|| format!("{}: no such player: {line}", path.display()))?;
            match Command::from_packet(player, kind as u8, a as u32, b as u32) {
                Some(command) => script.orders.push((turn, command)),
                None => warn!("command packet {kind:#x} is not understood yet: {line}"),
            }
        }
        Ok(Self(script))
    }

    /// The orders to give on a turn.
    pub fn orders_on(&self, turn: u64) -> impl Iterator<Item = Command> + '_ {
        self.0
            .orders
            .iter()
            .filter(move |(at, _)| *at == turn)
            .map(|(_, command)| command.clone())
    }

    /// The orders given so far, to be given again on the same turns.
    pub fn from_played(played: &Played) -> Self {
        Self(played.0.clone())
    }

    /// The orders, one of the original's command packets to a line, and
    /// the views, as [`Script::load`] reads them; by turn.
    pub fn to_lines(&self) -> Vec<String> {
        let orders = self.0.orders.iter().filter_map(|(turn, command)| {
            let (tribe, kind, a, b) = command.to_packet()?;
            Some((
                *turn,
                serde_json::json!({
                    "turn": turn,
                    "player": tribe.index(),
                    "type": kind,
                    "a": a,
                    "b": b,
                }),
            ))
        });
        let views = self.0.views.iter().map(|(turn, tribe, view)| {
            let mut line = serde_json::json!({
                "turn": turn,
                "view": [view.at.x, view.at.z, view.angle],
            });
            if *tribe != Tribe::Blue {
                line["player"] = tribe.index().into();
            }
            (*turn, line)
        });
        let mut lines: Vec<(u64, serde_json::Value)> = views.chain(orders).collect();
        lines.sort_by_key(|(turn, _)| *turn);
        lines
            .into_iter()
            .map(|(_, line)| line.to_string())
            .collect()
    }
}

impl Script {
    /// Plays one turn of a world, giving the orders that are for it and
    /// then any others, the player looking where this says from this
    /// turn, or else where `looking` says. Logs what was given, and where
    /// the player looked if that changed.
    pub fn play_turn(
        &self,
        world: &mut pop_world::World,
        others: &mut Vec<Command>,
        looking: Option<View>,
        log: &mut Log,
    ) {
        let turn = world.tick;
        let me = crate::orders::player();
        let mut views: Vec<(Tribe, View)> = self
            .0
            .views
            .iter()
            .filter(|(at, ..)| *at == turn)
            .map(|&(_, tribe, view)| (tribe, view))
            .collect();
        if let Some(view) = looking
            && !views.iter().any(|(tribe, _)| *tribe == me)
        {
            views.push((me, view));
        }
        look_from(world, turn, views, log);
        let mut commands: Vec<Command> = self
            .0
            .orders
            .iter()
            .filter(|(at, _)| *at == turn)
            .map(|(_, command)| command.clone())
            .collect();
        commands.append(others);
        pop_sim::step(world, &commands);
        log.orders
            .extend(commands.into_iter().map(|command| (turn, command)));
    }
}

/// Has the player look where the camera does: at the place it turns
/// about, the way it faces.
fn look(
    orbit: Res<crate::camera::OrbitCamera>,
    focus: Res<pop_render::ViewFocus>,
    mut looking: ResMut<Looking>,
) {
    // The camera looks along -z turned by its yaw; the simulation's
    // angles go from +z, a quarter turn to +x.
    let (sin, cos) = orbit.yaw.sin_cos();
    let angle = pop_sim::motion::bearing((-sin * 4096.0) as i32, (-cos * 4096.0) as i32);
    looking.0 = Some(View {
        at: crate::orders::world_pos(focus.cells),
        angle,
    });
}

fn run_turn(
    mut world: ResMut<GameWorld>,
    mut script: ResMut<Script>,
    looking: Res<Looking>,
    mut orders: ResMut<Orders>,
    mut played: ResMut<Played>,
    net: Option<ResMut<crate::net::Net>>,
    opener: Res<crate::levels::Opener>,
    list: Res<crate::levels::LevelList>,
) {
    if let Some(mut net) = net {
        // The player's own orders from `--commands` are given for their
        // turns.
        if let Some(turn) = net.giving(world.0.tick) {
            let me = crate::orders::player();
            orders.0.extend(
                script
                    .orders_on(turn)
                    .filter(|command| command.to_packet().is_some_and(|(tribe, ..)| tribe == me)),
            );
        }
        play_together(
            &mut world.0,
            &mut net,
            &mut orders.0,
            looking.0,
            &mut played.0,
        );
        // A while after the game is over the level begins again, on the
        // same turn for every player. With nobody else left, it stays
        // over.
        if world.0.won && !net.alone() {
            let over = net.over_on(world.0.tick);
            if world.0.tick >= over + crate::levels::ENDING_TURNS {
                match opener.open_for(list.current, net.players()) {
                    Ok(mut opened) => {
                        info!("the game is over: level {} begins again", list.current);
                        net.begin_again();
                        crate::net::set_up(&mut opened, &net);
                        world.0 = opened;
                        played.0.clear();
                        orders.0.clear();
                        // The orders of `--commands` were for the level
                        // as it began.
                        *script = Script::default();
                    }
                    Err(e) => error!("cannot load {e}"),
                }
            }
        }
        return;
    }
    // The orders go as the original's packets would carry them, so that
    // what is played is what a saved game gives again: a walk, for one,
    // ends in the middle of a half cell.
    let mut sent = orders
        .0
        .drain(..)
        .map(|command| {
            command
                .to_packet()
                .and_then(|(tribe, kind, a, b)| Command::from_packet(tribe, kind, a, b))
                .unwrap_or(command)
        })
        .collect();
    script.play_turn(&mut world.0, &mut sent, looking.0, &mut played.0);
}

/// A turn of a game of several players: this player's orders go to the
/// others, and the turn is played once every player's are in, each
/// player looking where it said.
fn play_together(
    world: &mut pop_world::World,
    net: &mut crate::net::Net,
    orders: &mut Vec<Command>,
    looking: Option<View>,
    log: &mut Log,
) {
    net.hear();
    net.give(world.tick, orders, looking);
    let turn = world.tick;
    let Some((commands, views)) = net.take(turn) else {
        return;
    };
    look_from(world, turn, views, log);
    pop_sim::step(world, &commands);
    // Every player's game should be the same: what to compare if not.
    if turn % 100 == 0 {
        info!(
            "turn {turn}: seed {:08x}, {} things",
            world.random.seed,
            world.things().count()
        );
    }
    log.orders
        .extend(commands.into_iter().map(|command| (turn, command)));
}

/// Has each player look where it says on a turn, logging where it looks
/// if that changed.
fn look_from(world: &mut pop_world::World, turn: u64, views: Vec<(Tribe, View)>, log: &mut Log) {
    for (tribe, view) in views {
        let state = &mut world.tribes[tribe.index()];
        if (state.view, state.view_angle) != (view.at, view.angle) {
            state.view = view.at;
            state.view_angle = view.angle;
            log.views.push((turn, tribe, view));
        }
    }
}
