//! Populous: The Beginning map viewer.

mod ambient;
mod camera;
mod cli;
mod game;
mod ending;
mod flyby;
mod hud;
mod laying;
mod levels;
mod minimap;
mod net;
mod orders;
mod overlay;
mod panel;
mod saves;
mod sounds;
mod spells;
mod told;
mod views;

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{PresentMode, WindowResolution};
use pop_assets::Constants;
use pop_assets::level::Level;
use pop_render::{GameFiles, GameWorld, PopRenderPlugin};
use pop_world::{BuildingShapes, Rules};

use crate::cli::Args;
use crate::levels::{LevelList, Opener};

fn main() {
    let args = match Args::parse() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}\n\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };

    let game =
        match pop_assets::install::locate(&args.game, &pop_assets::install::default_cache_dir()) {
            Ok(game) => game,
            Err(e) => {
                eprintln!("Could not find the game files: {e}\n\n{}", cli::USAGE);
                std::process::exit(1);
            }
        };
    let levels = Level::available(&game);
    let mut number = args
        .level
        .unwrap_or_else(|| levels.first().copied().unwrap_or(1));
    // In a game of several players the host says which level, and which
    // tribe is whose.
    let net = match (args.host, &args.join) {
        (Some(port), _) => Some(net::Net::host(
            port,
            args.players.clamp(2, 4),
            number,
            args.setup,
        )),
        (None, Some(address)) => Some(net::Net::join(address).map(|(net, welcome)| {
            number = welcome.level;
            orders::choose_player(welcome.tribe);
            net
        })),
        (None, None) => None,
    };
    let net = match net.transpose() {
        Ok(net) => net,
        Err(e) => {
            eprintln!("Could not start the game of several players: {e}");
            std::process::exit(1);
        }
    };
    let shapes = match BuildingShapes::load(&game) {
        Ok(shapes) => shapes,
        Err(e) => {
            eprintln!("Could not load the buildings' shapes: {e}");
            std::process::exit(1);
        }
    };

    let script = match args.commands.as_deref().map(game::Script::load) {
        Some(Ok(script)) => script,
        Some(Err(message)) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
        None => game::Script::default(),
    };
    // Without the executable Armageddon raises no arena, and no spell is
    // one a tribe may have.
    let exe = pop_assets::executable::Executable::load(&game)
        .inspect_err(|e| eprintln!("Could not read the game's executable: {e}"))
        .ok();
    // What the balance file does not name is the game's built-in number,
    // or without the executable the port's own.
    let mut constants = Constants::load(&game).unwrap_or_else(|e| {
        eprintln!("Could not load the balance file: {e}");
        Constants::default()
    });
    if let Some(exe) = &exe {
        constants.fill_in(exe);
    }
    let mut rules = Rules::from_constants(&constants);
    if let Some(exe) = &exe {
        rules.take_executable(exe);
    }
    match pop_assets::anim::Animations::load(&game) {
        Ok(animations) => rules.take_animations(&animations),
        Err(e) => eprintln!("Could not read the animations: {e}"),
    }
    let opener = Opener {
        game: game.clone(),
        shapes,
        rules,
    };
    let mut world = match opener.open_for(number, net.as_ref().map_or(1, |net| net.players())) {
        Ok(world) => world,
        Err(e) => {
            eprintln!("Could not load {e}");
            std::process::exit(1);
        }
    };
    if let Some(net) = &net {
        net::set_up(&mut world, net);
    }
    // Nor are turns played ahead in a game of several players.
    let ahead = if net.is_some() { 0 } else { args.turns };
    for _ in 0..ahead {
        script.play_turn(&mut world, &mut Vec::new(), None, &mut game::Log::default());
    }

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Populous: The Beginning".into(),
                    resolution: WindowResolution::new(args.width, args.height)
                        .with_scale_factor_override(1.0),
                    present_mode: PresentMode::AutoVsync,
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                file_path: assets_dir().to_string_lossy().into_owned(),
                ..default()
            }),
    )
    .add_plugins(PopRenderPlugin {
        assets_dir: assets_dir(),
    })
    .add_plugins(camera::CameraPlugin)
    .add_plugins(hud::HudPlugin)
    .add_plugins(game::GamePlugin)
    .add_plugins(orders::OrdersPlugin)
    .add_plugins(laying::LayingPlugin)
    .add_plugins(minimap::MinimapPlugin)
    .add_plugins(overlay::OverlayPlugin)
    .add_plugins(panel::PanelPlugin)
    .add_plugins(saves::SavesPlugin)
    .add_plugins(spells::SpellsPlugin)
    .add_plugins(told::ToldPlugin)
    .add_plugins(ending::EndingPlugin)
    .add_plugins(views::ViewsPlugin)
    .insert_resource(hud::HudVisible(args.screenshot.is_none()))
    .insert_resource(pop_render::effects::ShowMarkers(args.markers))
    .insert_resource(GameFiles(game))
    .insert_resource(GameWorld(world))
    .insert_resource(script)
    .insert_resource(orders::ScriptedClicks(
        args.clicks
            .iter()
            .map(|&(frame, from, to)| (frame, Vec2::from(from), Vec2::from(to)))
            .collect(),
    ))
    .insert_resource(opener)
    .insert_resource(LevelList {
        levels,
        current: number,
    })
    .insert_resource(camera::OrbitCamera::from_args(&args))
    .add_systems(Update, (switch_level, levels::move_on));

    // A level's script flies the camera about, but not one the command
    // line has placed or is clicking about with.
    if args.focus.is_none() && args.clicks.is_empty() {
        app.add_plugins(flyby::FlybyPlugin);
    }
    if let Some(net) = net {
        app.insert_resource(net);
    }

    if let Some(path) = args.screenshot.clone() {
        app.insert_resource(ScreenshotJob {
            path,
            after_frames: args.frames,
        })
        .add_systems(Update, screenshot_and_exit);
    } else {
        // Unattended runs for a screenshot are kept quiet.
        app.add_plugins(sounds::SoundsPlugin);
    }
    app.run();
}

/// The `assets` directory: next to the executable when packaged, else the
/// workspace's.
fn assets_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.join("assets").is_dir()
    {
        return dir.join("assets");
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}

/// Page Up / Page Down step through the levels.
fn switch_level(
    keys: Res<ButtonInput<KeyCode>>,
    opener: Res<Opener>,
    mut list: ResMut<LevelList>,
    mut world: ResMut<GameWorld>,
    mut played: ResMut<game::Played>,
    net: Option<Res<net::Net>>,
) {
    if net.is_some() {
        return;
    }
    let step: i32 = if keys.just_pressed(KeyCode::PageDown) {
        1
    } else if keys.just_pressed(KeyCode::PageUp) {
        -1
    } else {
        return;
    };
    let Some(index) = list.levels.iter().position(|&n| n == list.current) else {
        return;
    };
    let next = list.levels[(index as i32 + step).rem_euclid(list.levels.len() as i32) as usize];
    match opener.open(next) {
        Ok(opened) => {
            list.current = next;
            world.0 = opened;
            played.0.clear();
        }
        Err(e) => error!("cannot load {e}"),
    }
}

#[derive(Resource)]
struct ScreenshotJob {
    path: PathBuf,
    after_frames: u32,
}

/// For unattended visual checks: render a while, save one frame, quit.
fn screenshot_and_exit(
    mut commands: Commands,
    job: Res<ScreenshotJob>,
    mut frame: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    *frame += 1;
    if *frame == job.after_frames {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(job.path.clone()));
    }
    if *frame == job.after_frames + 30 {
        exit.write(AppExit::Success);
    }
}
