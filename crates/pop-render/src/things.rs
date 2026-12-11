//! Buildings, trees and other modelled things.
//!
//! Each gets an entity with a mesh; a system puts it where the world says it
//! is, every frame, because where that is in render space depends on the
//! camera (the planet turns under it) and on the land (which can move).

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use pop_assets::object3d::ModelBank;
use pop_assets::palette::Palette;
use pop_world::{FULL_TURN, SceneryKind, Thing, ThingClass, ThingId, VehicleKind};

use crate::GameWorld;
use crate::globe::{HEIGHT_UNITS_PER_CELL, ViewFocus, cells_of, wrap_delta};
use crate::land_field::RenderLand;
use crate::models::{model_mesh, model_mesh_of};

#[derive(Component)]
pub struct ThingView {
    pub id: ThingId,
    /// Kept afloat rather than following the sea bed.
    floats: bool,
}

/// What a view shows: the game's number for the model, and for a
/// building under way below its last stage, the stage, of which only
/// the faces the stage shows are drawn (bit `stage` of a face's second
/// flags, as `0x407860` reads them); finished, every face is.
type Shown = (usize, Option<u8>);

fn shown(world: &pop_world::World, thing: &Thing) -> Option<Shown> {
    // A head an angel breaks out of is drawn with what is left of the
    // model it breaks up as.
    if let Some(head) = thing.head
        && world.shattered.contains(&thing.id)
    {
        return Some((HEAD_BREAKING, Some(head.broken.min(3))));
    }
    let stage = thing
        .building
        .filter(|building| building.under_way && building.progress <= 3)
        .map(|building| building.progress);
    Some((model_index(thing)?, stage))
}

/// The model of the level's bank a stone head breaks up as.
const HEAD_BREAKING: usize = 0x9d;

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
            // A fire's look is object model 5 (type 2, index 5), which
            // only banks 2 to 6 have: on a level of another bank the
            // original draws nothing of it, only the smoke it sends up.
            SceneryKind::Fire => 5,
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
    /// Meshes built so far, by what they show.
    meshes: HashMap<Shown, Option<Handle<Mesh>>>,
    /// The view of each thing drawn, and what it shows.
    views: HashMap<ThingId, (Entity, Shown)>,
    /// Each thing drawn shaken: how often it has been drawn so since it was
    /// shaken, and the mesh it is drawn with this frame.
    shaking: HashMap<ThingId, (u8, Option<Handle<Mesh>>)>,
}

impl ThingModels {
    pub fn new(bank: ModelBank, palette: Palette, material: Handle<StandardMaterial>) -> Self {
        Self {
            bank,
            palette,
            material,
            meshes: HashMap::new(),
            views: HashMap::new(),
            shaking: HashMap::new(),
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
        let Some(index) = shown(&world.0, thing) else {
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
            bank.game_model(index.0).map(|model| {
                // Kept in the main world too: a shaken thing's mesh is
                // made from its points (`shake_things`).
                let mut mesh = match index.1 {
                    Some(stage) => {
                        model_mesh_of(model, palette, |face| face.flags2 & (1 << stage) != 0)
                    }
                    None => model_mesh(model, palette),
                };
                mesh.asset_usage = RenderAssetUsages::all();
                meshes.add(mesh)
            })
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
        // A vehicle is drawn as high as it is: a balloon in the air, a
        // boat bobbing.
        if matches!(thing.class, ThingClass::Vehicle(_)) {
            height = height.max(thing.height as f32 / HEIGHT_UNITS_PER_CELL);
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
        transform.scale = Vec3::ONE;
    }
}

/// How far, in 256ths of a cell, a point of a shaken thing is pushed for
/// each 256th of a cell it stands above the thing's foot, in 256ths; it
/// is pushed for no more than a cell's height.
const SHAKE_PUSH: i32 = 20;
/// How far from the middle of the cell that shook it a point is pushed
/// less, squared, in 256ths of a cell: at this far, not at all.
const SHAKE_REACH: i32 = 0x10_0000;

/// Draws a tree or building a shot or a Blast's wave shook (`0x4762b0`):
/// each point above its foot pushed away from the middle of the cell that
/// shook it, the higher (up to a cell's height) the further, the nearer
/// that middle the further; half as far the first time it is drawn so, a
/// quarter the second and an eighth the third; the fourth time the mark
/// is gone and it is drawn as it stands. It goes by the frames drawn, as
/// the original's does.
pub fn shake_things(
    mut world: ResMut<GameWorld>,
    models: Option<ResMut<ThingModels>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut views: Query<(&ThingView, &mut Mesh3d)>,
) {
    let Some(mut models) = models else {
        return;
    };
    let models = &mut *models;
    let mut done = Vec::new();
    for (view, mut shown) in &mut views {
        let Some(thing) = world.0.thing(view.id) else {
            continue;
        };
        let Some(&(_, index)) = models.views.get(&view.id) else {
            continue;
        };
        let Some(Some(plain)) = models.meshes.get(&index).cloned() else {
            continue;
        };
        let Some((cx, cz)) = thing.shaken_from else {
            if let Some((_, Some(mesh))) = models.shaking.remove(&view.id) {
                meshes.remove(&mesh);
                shown.0 = plain;
            }
            continue;
        };
        let (drawn, mesh) = models.shaking.entry(view.id).or_insert((1, None));
        let shift = *drawn;
        *drawn += 1;
        if let Some(old) = mesh.take() {
            meshes.remove(&old);
        }
        if *drawn >= 5 {
            models.shaking.remove(&view.id);
            done.push(view.id);
            shown.0 = plain;
            continue;
        }
        let Some(positions) = meshes
            .get(&plain)
            .and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_POSITION))
            .and_then(|positions| positions.as_float3())
            .map(<[[f32; 3]]>::to_vec)
        else {
            continue;
        };
        let middle = Vec2::new(cx as f32 + 0.5, cz as f32 + 0.5);
        let at = wrap_delta(cells_of(thing.pos) - middle);
        let turn = Quat::from_rotation_y(-(thing.angle as f32) / FULL_TURN as f32 * TAU);
        let shaken: Vec<[f32; 3]> = positions
            .into_iter()
            .map(|point| {
                let placed = turn * Vec3::from(point);
                let up = ((placed.y * HEIGHT_UNITS_PER_CELL) as i32).min(0x100);
                if up < 1 {
                    return point;
                }
                let across = (at + Vec2::new(placed.x, placed.z)) * HEIGHT_UNITS_PER_CELL;
                let (dx, dz) = (across.x as i32, across.y as i32);
                let near = SHAKE_REACH - (dx * dx + dz * dz).min(SHAKE_REACH);
                let push = ((up * SHAKE_PUSH >> 8) as i64 * near as i64 >> 20) as i32 >> shift;
                if push < 1 {
                    return point;
                }
                let away = Vec2::new(dx as f32, dz as f32).normalize_or_zero()
                    * (push as f32 / HEIGHT_UNITS_PER_CELL);
                let moved = turn.inverse() * Vec3::new(away.x, 0.0, away.y);
                (Vec3::from(point) + moved).to_array()
            })
            .collect();
        let Some(mut copy) = meshes.get(&plain).cloned() else {
            continue;
        };
        copy.insert_attribute(Mesh::ATTRIBUTE_POSITION, shaken);
        let copy = meshes.add(copy);
        shown.0 = copy.clone();
        *mesh = Some(copy);
    }
    // The drawing clears the mark, so another shot can shake it again.
    for id in done {
        if let Some(thing) = world.bypass_change_detection().0.things.get_mut(id) {
            thing.shaken_from = None;
        }
    }
}
