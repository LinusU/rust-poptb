//! Populous: The Beginning map viewer.

mod camera;
mod cli;
mod game;
mod hud;
mod orders;

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{PresentMode, WindowResolution};
use pop_assets::Constants;
use pop_assets::level::Level;
use pop_assets::object3d::ModelBank;
use pop_render::{GameFiles, GameWorld, PopRenderPlugin};
use pop_world::{BuildingShapes, Rules, World};

use crate::cli::Args;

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
    let number = args
        .level
        .unwrap_or_else(|| levels.first().copied().unwrap_or(1));
    let level = match Level::load(&game, number) {
        Ok(level) => level,
        Err(e) => {
            eprintln!("Could not load level {number}: {e}");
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
    // Without the balance file the game's built-in numbers are played by.
    let mut rules = match Constants::load(&game) {
        Ok(constants) => Rules::from_constants(&constants),
        Err(e) => {
            eprintln!("Could not load the balance file: {e}");
            Rules::default()
        }
    };
    // Without the models the stock ones' numbers are played by.
    match ModelBank::load_for_level(&game, level.header.object_bank) {
        Ok(bank) => rules.take_models(&bank),
        Err(e) => eprintln!("Could not load the 3D models: {e}"),
    }
    // Without the executable Armageddon raises no arena.
    match pop_assets::executable::Executable::load(&game) {
        Ok(exe) => rules.take_executable(&exe),
        Err(e) => eprintln!("Could not read the game's executable: {e}"),
    }
    let mut world = World::from_level(&level, &shapes, rules);
    pop_sim::begin(&mut world);
    for _ in 0..args.turns {
        script.play_turn(&mut world, &mut Vec::new());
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
    .insert_resource(hud::HudVisible(args.screenshot.is_none()))
    .insert_resource(GameFiles(game))
    .insert_resource(GameWorld(world))
    .insert_resource(script)
    .insert_resource(orders::ScriptedClicks(
        args.clicks
            .iter()
            .map(|&(frame, x, y)| (frame, Vec2::new(x, y)))
            .collect(),
    ))
    .insert_resource(Shapes(shapes))
    .insert_resource(LevelList {
        levels,
        current: number,
    })
    .insert_resource(camera::OrbitCamera::from_args(&args))
    .add_systems(Update, switch_level);

    if let Some(path) = args.screenshot.clone() {
        app.insert_resource(ScreenshotJob {
            path,
            after_frames: args.frames,
        })
        .add_systems(Update, screenshot_and_exit);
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

#[derive(Resource)]
struct Shapes(BuildingShapes);

#[derive(Resource)]
struct LevelList {
    levels: Vec<u16>,
    current: u16,
}

/// Page Up / Page Down step through the levels.
fn switch_level(
    keys: Res<ButtonInput<KeyCode>>,
    files: Res<GameFiles>,
    shapes: Res<Shapes>,
    mut list: ResMut<LevelList>,
    mut world: ResMut<GameWorld>,
) {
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
    match Level::load(&files.0, next) {
        Ok(level) => {
            list.current = next;
            let rules = world.0.rules.clone();
            world.0 = World::from_level(&level, &shapes.0, rules);
            pop_sim::begin(&mut world.0);
        }
        Err(e) => error!("cannot load level {next}: {e}"),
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
