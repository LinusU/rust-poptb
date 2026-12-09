//! Buildings, trees and other modelled things.
//!
//! Each gets an entity with a mesh; a system puts it where the world says it
//! is, every frame, because where that is in render space depends on the
//! camera (the planet turns under it) and on the land (which can move).

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::prelude::*;
use pop_assets::object3d::ModelBank;
use pop_assets::palette::Palette;
use pop_world::{FULL_TURN, SceneryKind, Thing, ThingClass, ThingId, VehicleKind};

use crate::GameWorld;
use crate::globe::{HEIGHT_UNITS_PER_CELL, ViewFocus, cells_of};
use crate::land_field::RenderLand;
use crate::models::model_mesh;

#[derive(Component)]
pub struct ThingView {
    pub id: ThingId,
    /// Kept afloat rather than following the sea bed.
    floats: bool,
}

/// Which model shows a thing, as the game numbers models.
fn model_index(thing: &Thing) -> Option<usize> {
    let tribe = thing.tribe.map(|t| t.index()).unwrap_or(0);
    Some(match thing.class {
        ThingClass::Building(kind) => kind.model(tribe, thing.look),
        ThingClass::Marker(6, pop_world::building::ADD_ON) => {
            pop_world::building::add_on_model(thing.look)
        }
        ThingClass::Scenery(kind) => match kind {
            SceneryKind::Tree(species) => 13 + species as usize,
            SceneryKind::StoneHead => 45,
            SceneryKind::ReincarnationPillar => 30,
            SceneryKind::Decoration(model) if model != 0 => model as usize,
            _ => return None,
        },
        ThingClass::Vehicle(VehicleKind::Boat) => 143,
        ThingClass::Vehicle(VehicleKind::Balloon) => 144,
        _ => return None,
    })
}

/// What the models of the current level are drawn with, and which thing
/// each view shows.
#[derive(Resource)]
pub struct ThingModels {
    bank: ModelBank,
    palette: Palette,
    material: Handle<StandardMaterial>,
    /// Meshes built so far, by the game's model number.
    meshes: HashMap<usize, Option<Handle<Mesh>>>,
    /// The view of each thing drawn, and the model it shows.
    views: HashMap<ThingId, (Entity, usize)>,
}

impl ThingModels {
    pub fn new(bank: ModelBank, palette: Palette, material: Handle<StandardMaterial>) -> Self {
        Self {
            bank,
            palette,
            material,
            meshes: HashMap::new(),
            views: HashMap::new(),
        }
    }
}

/// Keeps a view for every modelled thing of the world: one for each thing
/// made since the last frame, none for those gone, and a new one for a
/// thing whose model changed (or whose slot went to another thing).
pub fn sync_things(
    mut commands: Commands,
    world: Res<GameWorld>,
    models: Option<ResMut<ThingModels>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(mut models) = models else {
        return;
    };
    let models = &mut *models;
    let mut seen = std::collections::HashSet::new();
    for thing in world.0.things().filter(|thing| !thing.dormant) {
        let Some(index) = model_index(thing) else {
            continue;
        };
        seen.insert(thing.id);
        if let Some(&(entity, shown)) = models.views.get(&thing.id) {
            if shown == index {
                continue;
            }
            commands.entity(entity).despawn();
            models.views.remove(&thing.id);
        }
        let (bank, palette) = (&models.bank, &models.palette);
        let mesh = models.meshes.entry(index).or_insert_with(|| {
            bank.game_model(index)
                .map(|model| meshes.add(model_mesh(model, palette)))
        });
        let Some(mesh) = mesh.clone() else {
            continue;
        };
        let entity = commands
            .spawn((
                ThingView {
                    id: thing.id,
                    floats: matches!(thing.class, ThingClass::Vehicle(_)),
                },
                Mesh3d(mesh),
                MeshMaterial3d(models.material.clone()),
                Transform::default(),
                crate::LevelScoped,
            ))
            .id();
        models.views.insert(thing.id, (entity, index));
    }
    models.views.retain(|id, (entity, _)| {
        let keep = seen.contains(id);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });
}

/// Stands every modelled thing on the planet.
pub fn place_things(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    mut views: Query<(&ThingView, &mut Transform)>,
) {
    for (view, mut transform) in &mut views {
        let Some(thing) = world.0.thing(view.id) else {
            continue;
        };
        let cells = cells_of(thing.pos);
        let mut height = land.height_at(cells);
        if view.floats {
            height = height.max(0.0);
        }
        // A standing stone rising out of the ground, or sinking back, is
        // as far below it as the simulation has it.
        if thing.stone.is_some() {
            let below = thing.height - world.0.land.height_at(thing.pos);
            height += below as f32 / HEIGHT_UNITS_PER_CELL;
        }
        let (position, upright) = focus.place(cells, height);
        let turn = Quat::from_rotation_y(-(thing.angle as f32) / FULL_TURN as f32 * TAU);
        transform.translation = position;
        transform.rotation = upright * turn;
        // A building under way stands as far as it has come, a fifth more
        // for each of its stages.
        let stood = match thing.building {
            Some(building) if building.under_way => (building.progress.min(3) as f32 + 1.0) / 5.0,
            _ => 1.0,
        };
        transform.scale = Vec3::new(1.0, stood, 1.0);
    }
}
