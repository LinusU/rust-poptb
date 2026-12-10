//! Bevy rendering of a `pop_world::World`.
//!
//! The renderer only ever *observes* the world. It keeps its own derived
//! data (dense height field, materials, meshes) and refreshes it when the
//! world says it changed.

pub mod effects;
pub mod globe;
pub mod grass;
pub mod land_field;
pub mod models;
pub mod plans;
pub mod sky;
pub mod sprites;
pub mod style;
pub mod terrain;
pub mod terrain_layers;
pub mod texture_util;
pub mod things;
pub mod water;

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::shader::Shader;
use pop_assets::GameDir;
use pop_assets::land_style::LandStyle;
use pop_assets::object_texture::ObjectTextures;
use pop_assets::object3d::ModelBank;
use pop_world::World;

pub use globe::ViewFocus;
use grass::GrassMaterial;
use land_field::RenderLand;
use sky::SkyMaterial;
use sprites::SpriteAtlas;
use style::StyleTables;
use terrain::TerrainMaterial;
use terrain_layers::TerrainLayers;
use water::WaterMaterial;

/// The world being shown. Owned by the app; simulation mutates it, the
/// renderer reads it.
#[derive(Resource)]
pub struct GameWorld(pub World);

/// The user's game files.
#[derive(Resource, Clone)]
pub struct GameFiles(pub GameDir);

/// Marks everything spawned for the current level, so that switching level
/// is a matter of despawning these.
#[derive(Component, Clone, Copy)]
pub struct LevelScoped;

/// Shader modules that others import; held so they stay loaded.
#[derive(Resource)]
struct SharedShaders(#[allow(dead_code)] Vec<Handle<Shader>>);

pub struct PopRenderPlugin {
    /// Where this project's own assets (shaders, terrain textures) live.
    pub assets_dir: PathBuf,
}

impl Plugin for PopRenderPlugin {
    fn build(&self, app: &mut App) {
        let layers = {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            TerrainLayers::load(&self.assets_dir, &mut images)
                .unwrap_or_else(|e| panic!("cannot load terrain textures: {e}"))
        };
        let shared = SharedShaders(vec![
            app.world()
                .resource::<AssetServer>()
                .load("shaders/common.wesl"),
        ]);
        app.add_plugins((
            MaterialPlugin::<TerrainMaterial>::default(),
            MaterialPlugin::<WaterMaterial>::default(),
            MaterialPlugin::<SkyMaterial>::default(),
            MaterialPlugin::<GrassMaterial>::default(),
        ))
        .insert_resource(layers)
        .insert_resource(shared)
        .init_resource::<ViewFocus>()
        .init_resource::<effects::ShowMarkers>()
        .init_resource::<effects::FirstSeen>()
        .init_resource::<plans::Plans>()
        .add_systems(Update, setup_level.run_if(level_changed))
        // Everything that follows the camera or the world runs late, in
        // one place, so that all of it sees the same state each frame.
        .add_systems(
            PostUpdate,
            (
                refresh_land,
                terrain::update_terrain_params,
                terrain::update_heat,
                water::update_water_params,
                sky::update_sky_params,
                sky::apply_sky_environment
                    .run_if(resource_exists_and_changed::<sky::SkyEnvironment>),
                grass::update_grass_params,
                things::sync_things,
                things::place_things,
                things::shake_things,
                sprites::update_sprites,
                effects::update_effects,
                effects::draw_streaks,
                effects::draw_insects,
                plans::update_plans,
            )
                .chain()
                .run_if(resource_exists::<RenderLand>)
                .before(TransformSystems::Propagate),
        );
    }
}

/// True when the world resource was replaced by a different level (rather
/// than merely mutated by the simulation).
fn level_changed(world: Option<Res<GameWorld>>, mut shown: Local<Option<u16>>) -> bool {
    let Some(world) = world else {
        return false;
    };
    let number = world.0.info.number;
    if *shown == Some(number) {
        return false;
    }
    *shown = Some(number);
    true
}

fn setup_level(
    mut commands: Commands,
    world: Res<GameWorld>,
    files: Res<GameFiles>,
    old: Query<Entity, With<LevelScoped>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut terrain_materials: ResMut<Assets<TerrainMaterial>>,
    mut water_materials: ResMut<Assets<WaterMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    mut grass_materials: ResMut<Assets<GrassMaterial>>,
    mut focus: ResMut<ViewFocus>,
    layers: Res<TerrainLayers>,
) {
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let world = &world.0;
    let style = match LandStyle::load(&files.0, world.info.land_style) {
        Ok(style) => style,
        Err(e) => {
            error!("cannot load landscape style: {e}");
            return;
        }
    };
    let tables = StyleTables::derive(&style);
    let land = RenderLand::new(&world.land, &mut images);
    let ramp = images.add(tables.to_image());

    let grass = grass::spawn_grass(
        &mut commands,
        &mut meshes,
        &mut grass_materials,
        &land,
        ramp.clone(),
    );
    for grass in grass {
        commands.entity(grass).insert(LevelScoped);
    }
    let terrain = terrain::spawn_terrain(
        &mut commands,
        &mut meshes,
        &mut terrain_materials,
        &land,
        ramp,
        &tables,
        &layers,
        &mut images,
        &world.land,
    );
    commands.entity(terrain).insert(LevelScoped);
    let water = water::spawn_water(
        &mut commands,
        &mut meshes,
        &mut water_materials,
        &land,
        &tables,
    );
    commands.entity(water).insert(LevelScoped);

    let dome = sky::spawn_sky(
        &mut commands,
        &mut meshes,
        &mut sky_materials,
        &mut images,
        &style,
        &tables,
    );
    commands.entity(dome).insert(LevelScoped);

    // Things: models from the level's object bank, people as sprites.
    commands.remove_resource::<things::ThingModels>();
    match (
        ModelBank::load_for_level(&files.0, world.info.object_bank),
        ObjectTextures::load(&files.0, world.info.land_style),
    ) {
        (Ok(bank), Ok(textures)) => {
            let material = materials.add(StandardMaterial {
                base_color_texture: Some(
                    images.add(models::object_atlas(&textures, &style.palette)),
                ),
                alpha_mode: AlphaMode::Mask(0.5),
                perceptual_roughness: 0.85,
                reflectance: 0.25,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            let tiles =
                plans::PlanTiles::build(&textures, &style.palette, &mut images, &mut materials);
            let batch = tiles.spawn_batch(&mut commands, &mut meshes);
            commands.entity(batch).insert(LevelScoped);
            commands.insert_resource(tiles);
            commands.insert_resource(things::ThingModels::new(
                bank,
                style.palette.clone(),
                material,
            ));
        }
        (Err(e), _) | (_, Err(e)) => error!("cannot load models: {e}"),
    }
    match SpriteAtlas::build(&files.0, &style.palette, &mut images, &mut materials) {
        Ok(atlas) => {
            let batch = sprites::spawn_sprite_batch(&mut commands, &mut meshes, &atlas);
            commands.entity(batch).insert(LevelScoped);
            commands.insert_resource(atlas);
        }
        Err(e) => error!("cannot load sprites: {e}"),
    }
    match effects::EffectAtlas::build(&files.0, &style, &mut images, &mut materials) {
        Ok(atlas) => {
            for batch in effects::spawn_effect_batches(&mut commands, &mut meshes, &atlas) {
                commands.entity(batch).insert(LevelScoped);
            }
            commands.insert_resource(atlas);
        }
        Err(e) => error!("cannot load effect sprites: {e}"),
    }

    focus.look_at(world.default_focus());
    commands.insert_resource(tables);
    commands.insert_resource(land);
    info!(
        "level {} \"{}\": style {}, {} things",
        world.info.number,
        world.info.name,
        world.info.land_style,
        world.things().count()
    );
}

/// Rebuilds the render field when the simulation has changed the land.
fn refresh_land(
    world: Res<GameWorld>,
    mut land: ResMut<RenderLand>,
    mut images: ResMut<Assets<Image>>,
) {
    if land.revision == world.0.land.revision() {
        return;
    }
    land.rebuild(&world.0.land);
    let image = land.to_image();
    if let Some(mut slot) = images.get_mut(&land.texture) {
        *slot = image;
    }
}
