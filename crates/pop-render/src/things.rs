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

/// Meshes built so far for the current level's object bank.
#[derive(Resource, Default)]
pub struct ModelMeshes(HashMap<usize, Option<Handle<Mesh>>>);

#[allow(clippy::too_many_arguments)]
pub fn spawn_things(
    commands: &mut Commands,
    world: &pop_world::World,
    bank: &ModelBank,
    palette: &Palette,
    material: &Handle<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
    cache: &mut ModelMeshes,
    scope: impl Bundle + Clone,
) {
    for thing in world.things().filter(|thing| !thing.dormant) {
        let Some(index) = model_index(thing) else {
            continue;
        };
        let mesh = cache.0.entry(index).or_insert_with(|| {
            bank.game_model(index)
                .map(|model| meshes.add(model_mesh(model, palette)))
        });
        let Some(mesh) = mesh else {
            continue;
        };
        commands.spawn((
            ThingView {
                id: thing.id,
                floats: matches!(thing.class, ThingClass::Vehicle(_)),
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::default(),
            scope.clone(),
        ));
    }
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
