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
use pop_world::{BuildingKind, FULL_TURN, SceneryKind, Thing, ThingClass, ThingId, VehicleKind};

use crate::GameWorld;
use crate::globe::{ViewFocus, cells_of};
use crate::land_field::RenderLand;
use crate::models::model_mesh;

#[derive(Component)]
pub struct ThingView {
    pub id: ThingId,
    /// Kept afloat rather than following the sea bed.
    floats: bool,
}

/// Which model of the object bank shows a thing, in the index layout of
/// the 158-slot banks (`objs0-2` to `objs0-7`).
fn model_index(thing: &Thing) -> Option<usize> {
    let tribe = thing.tribe.map(|t| t.index()).unwrap_or(0);
    Some(match thing.class {
        ThingClass::Building(kind) => match kind {
            BuildingKind::SmallHut => 107 + tribe * 3,
            BuildingKind::MediumHut => 119 + tribe * 3,
            BuildingKind::LargeHut => 131 + tribe * 3,
            BuildingKind::GuardTower => 79 + tribe,
            BuildingKind::BoatHut => 83 + tribe,
            BuildingKind::BalloonHut => 87 + tribe,
            BuildingKind::SpyTrainer => 91 + tribe,
            BuildingKind::Temple => 95 + tribe,
            BuildingKind::FirewarriorTrainer => 99 + tribe,
            BuildingKind::WarriorTrainer => 103 + tribe,
            BuildingKind::VaultOfKnowledge => 152,
            BuildingKind::Prison => 156,
        },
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

/// The 194-slot bank (`objs0-0`) holds the same models with others
/// inserted between them; this is where each ended up.
fn to_large_bank(index: usize) -> usize {
    match index {
        0..=38 => index,
        39..=44 => index + 36,
        45..=50 => index + 37,
        51 => 90,
        52 => 89,
        156 => 94,
        157 => 19,
        _ => index + 38,
    }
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
    let large = bank.models.len() > 160;
    for thing in world.things() {
        let Some(index) = model_index(thing) else {
            continue;
        };
        let index = if large { to_large_bank(index) } else { index };
        let mesh = cache.0.entry(index).or_insert_with(|| {
            bank.get(index)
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
        let (position, upright) = focus.place(cells, height);
        let turn = Quat::from_rotation_y(-(thing.angle as f32) / FULL_TURN as f32 * TAU);
        transform.translation = position;
        transform.rotation = upright * turn;
    }
}
