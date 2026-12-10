//! The orbiting camera and scene lighting.
//!
//! The camera never travels: the world slides underneath it (see
//! `pop_render::globe`). Moving means changing the [`ViewFocus`]; the camera
//! itself only orbits the top of the planet.

use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::{CascadeShadowConfigBuilder, GlobalAmbientLight};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use pop_render::land_field::RenderLand;
use pop_render::style::StyleTables;
use pop_render::{GameWorld, ViewFocus};

use crate::cli::Args;

#[derive(Resource, Debug, Clone)]
pub struct OrbitCamera {
    /// Rotation around the vertical axis, radians.
    pub yaw: f32,
    /// Elevation above the horizon, radians.
    pub pitch: f32,
    /// Distance from the focus, cells.
    pub distance: f32,
    /// Height of the ground under the focus, smoothed.
    pub ground: f32,
    /// One-shot focus override from the command line.
    pub initial_focus: Option<Vec2>,
}

impl OrbitCamera {
    pub fn from_args(args: &Args) -> Self {
        Self {
            yaw: args.yaw.unwrap_or(30.0).to_radians(),
            pitch: args.pitch.unwrap_or(38.0).to_radians(),
            distance: args.distance.unwrap_or(13.0),
            ground: 0.0,
            initial_focus: args.focus.map(|(x, z)| Vec2::new(x, z)),
        }
    }
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_camera)
            .add_systems(
                Update,
                (
                    apply_initial_focus,
                    control_camera.run_if(crate::flyby::free),
                    place_camera,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    apply_atmosphere.run_if(resource_exists_and_changed::<StyleTables>),
                    apply_sunlight.run_if(resource_exists_and_changed::<GameWorld>),
                ),
            );
    }
}

#[derive(Component)]
struct Sun;

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Hdr,
        Exposure { ev100: 13.0 },
        Tonemapping::AcesFitted,
        Bloom::NATURAL,
        Msaa::Sample4,
        DistanceFog {
            falloff: FogFalloff::Linear {
                start: 30.0,
                end: 110.0,
            },
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 40f32.to_radians(),
            near: 0.1,
            far: 1500.0,
            ..default()
        }),
    ));
    commands.spawn((
        Sun,
        DirectionalLight {
            illuminance: 45_000.0,
            color: Color::srgb(1.0, 0.96, 0.88),
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            maximum_distance: 80.0,
            first_cascade_far_bound: 12.0,
            ..default()
        }
        .build(),
        Transform::from_rotation(sun_rotation(SUN_INCLINATION)),
    ));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.75, 0.85, 1.0),
        // The sky's cube map gives most of the light from above
        // (`pop_render::sky`); this is a little more for the shade.
        brightness: 3000.0,
        ..default()
    });
    commands.insert_resource(ClearColor(Color::srgb(0.02, 0.03, 0.06)));
}

fn apply_initial_focus(
    mut orbit: ResMut<OrbitCamera>,
    mut focus: ResMut<ViewFocus>,
    land: Option<Res<RenderLand>>,
) {
    if land.is_none() {
        return;
    }
    if let Some(cells) = orbit.initial_focus.take() {
        focus.cells = cells;
    }
}

fn control_camera(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut orbit: ResMut<OrbitCamera>,
    mut focus: ResMut<ViewFocus>,
) {
    let dt = time.delta_secs();
    let pressed = |codes: &[KeyCode]| codes.iter().any(|c| keys.pressed(*c));

    let mut turn = 0.0;
    if pressed(&[KeyCode::KeyQ]) {
        turn += 1.0;
    }
    if pressed(&[KeyCode::KeyE]) {
        turn -= 1.0;
    }
    orbit.yaw += turn * 1.6 * dt;
    if pressed(&[KeyCode::KeyR]) {
        orbit.pitch += 0.8 * dt;
    }
    if pressed(&[KeyCode::KeyF]) {
        orbit.pitch -= 0.8 * dt;
    }
    if buttons.pressed(MouseButton::Right) {
        orbit.yaw -= motion.delta.x * 0.005;
        orbit.pitch += motion.delta.y * 0.004;
    }
    orbit.pitch = orbit.pitch.clamp(8f32.to_radians(), 88f32.to_radians());
    orbit.distance = (orbit.distance * (1.0 - scroll.delta.y * 0.1)).clamp(3.0, 90.0);

    let mut step = Vec2::ZERO;
    if pressed(&[KeyCode::KeyW, KeyCode::ArrowUp]) {
        step.y -= 1.0;
    }
    if pressed(&[KeyCode::KeyS, KeyCode::ArrowDown]) {
        step.y += 1.0;
    }
    if pressed(&[KeyCode::KeyA, KeyCode::ArrowLeft]) {
        step.x -= 1.0;
    }
    if pressed(&[KeyCode::KeyD, KeyCode::ArrowRight]) {
        step.x += 1.0;
    }
    if step != Vec2::ZERO {
        // Screen-relative: "up" moves away from the camera.
        let (sin, cos) = orbit.yaw.sin_cos();
        let world = Vec2::new(step.x * cos + step.y * sin, -step.x * sin + step.y * cos);
        focus.cells += world.normalize() * orbit.distance * 0.9 * dt;
    }
}

fn place_camera(
    time: Res<Time>,
    focus: Res<ViewFocus>,
    land: Option<Res<RenderLand>>,
    world: Option<Res<GameWorld>>,
    mut frames: Local<u32>,
    mut orbit: ResMut<OrbitCamera>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
) {
    let target_ground = land
        .map(|l| l.height_at(focus.wrapped()).max(0.0))
        .unwrap_or(0.0);
    let blend = 1.0 - (-6.0 * time.delta_secs()).exp();
    orbit.ground += (target_ground - orbit.ground) * blend;

    *frames = frames.wrapping_add(1);
    let (along, across, turn) =
        world.map_or((0.0, 0.0, 0.0), |world| shaken(world.0.shake, *frames));
    let yaw = orbit.yaw + turn;
    let target = Vec3::new(0.0, orbit.ground, 0.0)
        + Quat::from_rotation_y(yaw) * Vec3::new(along, 0.0, across);
    let rotation = Quat::from_euler(EulerRot::YXZ, yaw, -orbit.pitch, 0.0);
    camera.translation = target + rotation * Vec3::new(0.0, 0.0, orbit.distance);
    camera.rotation = rotation;
}

/// How far the view is jolted on a frame while the world shakes it
/// (`0x47f510`): along and across by a draw each of up to the shake, half
/// either way, in world units, and turned by one of up to a sixteenth of
/// it, in 2048ths of a turn. The draws are the original's generator,
/// seeded by the frame. Given in cells and radians.
fn shaken(shake: u8, frame: u32) -> (f32, f32, f32) {
    let by = shake as u32;
    if by == 0 {
        return (0.0, 0.0, 0.0);
    }
    let mut seed = frame;
    let mut draw = || {
        let next = seed.wrapping_mul(0x24a1).wrapping_add(0x24df);
        seed = next.rotate_right(13);
        seed
    };
    let half = (by >> 1) as i32;
    let along = (draw() % by) as i32 - half;
    let across = (draw() % by) as i32 - half;
    let turn = if by >> 4 != 0 {
        (draw() % (by >> 4)) as i32 - (by >> 5) as i32
    } else {
        0
    };
    (
        along as f32 / 512.0,
        across as f32 / 512.0,
        turn as f32 * std::f32::consts::TAU / 2048.0,
    )
}

/// The sun's inclination until a level says otherwise.
const SUN_INCLINATION: u8 = 48;

/// Which way the sun shines from, the same on every level.
const SUN_BEARING: f32 = 0.9;

/// The sun stands as high as the level's inclination says (32 or 64 in
/// the levels), 128 being straight overhead; never quite flat nor
/// straight down.
fn sun_rotation(inclination: u8) -> Quat {
    let height = (inclination as f32 / 128.0 * 90.0).clamp(10.0, 80.0);
    Quat::from_euler(EulerRot::YXZ, SUN_BEARING, -height.to_radians(), 0.0)
}

/// Sets the sun as high as the level has it, when a level opens.
fn apply_sunlight(
    world: Res<GameWorld>,
    mut sun: Query<&mut Transform, With<Sun>>,
    mut shown: Local<Option<u16>>,
) {
    if *shown == Some(world.0.info.number) {
        return;
    }
    *shown = Some(world.0.info.number);
    for mut transform in &mut sun {
        transform.rotation = sun_rotation(world.0.info.sunlight.inclination);
    }
}

/// Tints haze and ambient light with the colour of the level's sky.
fn apply_atmosphere(
    style: Res<StyleTables>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut fogs: Query<&mut DistanceFog>,
) {
    let sky = style.sky;
    // Ambient light keeps the sky's hue but not its darkness.
    let hue = sky / sky.max_element().max(1e-3);
    let tint = Vec3::ONE.lerp(hue, 0.45);
    ambient.color = Color::linear_rgb(tint.x, tint.y, tint.z);
    for mut fog in &mut fogs {
        fog.color = Color::linear_rgba(sky.x, sky.y, sky.z, 0.85);
    }
}
