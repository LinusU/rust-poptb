//! Effects, shots and fires, drawn with the sprites of the effects bank
//! (`HFX20-0`).
//!
//! The original gives each effect an animation of its own; which frames
//! of the bank each one plays is not yet known, so each kind is drawn
//! with the run of frames in the bank that looks most like it: flames
//! for what burns, a burst for what explodes, a cloud for dust and smoke,
//! and so on. What an effect only does to the land or to people (raising
//! it, levelling it, a spell's unseen middle) is not drawn.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pop_assets::GameDir;
use pop_assets::palette::Palette;
use pop_assets::sprite::SpriteBank;
use pop_world::thing::{effect, shot};
use pop_world::{SceneryKind, Thing, ThingClass};

use crate::GameWorld;
use crate::globe::{HEIGHT_UNITS_PER_CELL, MODEL_UNITS_PER_CELL, ViewFocus, cells_of};
use crate::land_field::RenderLand;
use crate::sprites::{ATLAS_WIDTH, Cell, Packer, scatter};

/// World units covered by one pixel of an effect.
const UNITS_PER_PIXEL: f32 = 7.5;
/// Frames shown per second.
const FRAMES_PER_SECOND: f32 = 12.0;

/// A run of frames of the bank, and how large it is drawn.
#[derive(Debug, Clone, Copy)]
struct Look {
    first: usize,
    count: usize,
    scale: f32,
    /// Its middle at the point, rather than its foot.
    centred: bool,
}

const fn look(first: usize, count: usize, scale: f32, centred: bool) -> Look {
    Look {
        first,
        count,
        scale,
        centred,
    }
}

const FLAMES: Look = look(240, 16, 1.0, false);
const SMALL_FLAME: Look = look(312, 8, 1.0, false);
const FIREBALL: Look = look(320, 8, 1.2, true);
const BURST: Look = look(135, 15, 1.0, true);
const SMOKE: Look = look(20, 11, 1.0, false);
const DUST: Look = look(105, 13, 0.8, false);
const EMBERS: Look = look(32, 11, 1.0, true);
const DEBRIS: Look = look(231, 9, 1.0, true);
const SPLASH: Look = look(199, 19, 1.0, false);
const LIGHTNING: Look = look(224, 7, 2.0, false);
const TWISTER: Look = look(280, 15, 1.5, false);

/// How a thing is drawn from the effects bank, if it is.
fn look_of(thing: &Thing) -> Option<Look> {
    if thing
        .building
        .is_some_and(|building| building.burning.is_some())
    {
        return Some(look(FLAMES.first, FLAMES.count, 2.0, false));
    }
    Some(match thing.class {
        ThingClass::Scenery(SceneryKind::Fire) => FLAMES,
        ThingClass::Marker(8, model) => match model {
            shot::BLAST | shot::BOMB => FIREBALL,
            shot::CINDER => SMALL_FLAME,
            _ => return None,
        },
        ThingClass::Marker(7, model) => match model {
            effect::BLAZE | effect::KINDLING => FLAMES,
            effect::EMBER | effect::SCORCH | effect::GLOW => SMALL_FLAME,
            effect::BURST | effect::FLASH | effect::IMPACT => BURST,
            effect::BLAST | effect::LIGHTNING_WAVE => look(BURST.first, BURST.count, 1.6, true),
            effect::PUFF | effect::GUST => SMOKE,
            effect::DUST | effect::VENT => DUST,
            effect::DEBRIS | effect::LEAVES => DEBRIS,
            effect::SPLASH => SPLASH,
            effect::STRIKE | effect::STREAK | effect::BOLT => LIGHTNING,
            effect::WHIRLWIND | effect::FUNNEL => TWISTER,
            effect::SWARM | effect::INSECT | effect::MOTE => EMBERS,
            _ => return None,
        },
        _ => return None,
    })
}

#[derive(Resource)]
pub struct EffectAtlas {
    material: Handle<StandardMaterial>,
    /// Every sprite of the bank, by its number.
    cells: Vec<Option<Cell>>,
}

impl EffectAtlas {
    /// The bank's colours are those of the base palette (`pal0-0`),
    /// not the level's.
    pub fn build(
        game: &GameDir,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> pop_assets::Result<Self> {
        let palette = Palette::parse(&game.read("data/pal0-0.dat")?)?;
        let bank = SpriteBank::load_with_table(game, "data/hfx20-0.dat", "data/hfx20-0.tab")?;
        let mut packer = Packer::default();
        let mut cells = Vec::with_capacity(bank.len());
        for index in 0..bank.len() {
            let Some(image) = bank
                .decode(index)
                .filter(|image| image.width * image.height > 0)
            else {
                cells.push(None);
                continue;
            };
            let (ox, oy) = packer.allocate(image.width, image.height);
            for y in 0..image.height {
                for x in 0..image.width {
                    let at = y * image.width + x;
                    if image.mask[at] {
                        let c = palette.rgb(image.pixels[at]);
                        packer.put(ox + x, oy + y, [c[0], c[1], c[2], 255]);
                    }
                }
            }
            cells.push(Some(Cell {
                uv_min: Vec2::new(ox as f32, oy as f32),
                uv_max: Vec2::new((ox + image.width) as f32, (oy + image.height) as f32),
                left: -(image.width as f32) / 2.0,
                top: image.height as f32,
                size: Vec2::new(image.width as f32, image.height as f32),
            }));
        }
        let (pixels, height) = packer.finish();
        let scale = Vec2::new(1.0 / ATLAS_WIDTH as f32, 1.0 / height as f32);
        for cell in cells.iter_mut().flatten() {
            cell.uv_min *= scale;
            cell.uv_max *= scale;
        }
        let mut image = Image::new(
            Extent3d {
                width: ATLAS_WIDTH as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::nearest();
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(images.add(image)),
            // Fire and light give off their own, and glow over what is
            // behind them.
            alpha_mode: AlphaMode::Add,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        Ok(Self { material, cells })
    }
}

#[derive(Component)]
pub struct EffectBatch;

pub fn spawn_effect_batch(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    atlas: &EffectAtlas,
) -> Entity {
    crate::sprites::spawn_batch(commands, meshes, atlas.material.clone(), EffectBatch)
}

/// Rebuilds the quads of every effect, shot and fire.
pub fn update_effects(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    atlas: Option<Res<EffectAtlas>>,
    time: Res<Time>,
    camera: Query<&Transform, With<Camera3d>>,
    batch: Query<&Mesh3d, With<EffectBatch>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Some(atlas), Ok(camera), Ok(batch)) = (atlas, camera.single(), batch.single()) else {
        return;
    };
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for thing in world.0.things().filter(|thing| !thing.dormant) {
        let Some(look) = look_of(thing) else {
            continue;
        };
        let clock = time.elapsed_secs() * FRAMES_PER_SECOND + scatter(thing.id.0, 5) * 64.0;
        let Some(Some(cell)) = atlas.cells.get(look.first + clock as usize % look.count) else {
            continue;
        };
        let cells = cells_of(thing.pos);
        let ground = land.height_at(cells).max(0.0);
        // What flies is drawn where it is in the air.
        let height = (thing.height as f32 / HEIGHT_UNITS_PER_CELL).max(ground);
        let (point, upright) = focus.place(cells, height);
        let up = upright * Vec3::Y;
        let to_camera = (camera.translation - point).normalize_or_zero();
        let right = up.cross(to_camera).normalize_or_zero();
        let pixel = UNITS_PER_PIXEL / MODEL_UNITS_PER_CELL * look.scale;
        let lift = if look.centred { cell.size.y / 2.0 } else { 0.0 };
        let (left, top, size) = (
            cell.left * pixel,
            (cell.top - lift) * pixel,
            cell.size * pixel,
        );
        // A little towards the camera, so that a fire on a building is not
        // hidden inside it.
        let point = point + to_camera * 0.2;
        let base = positions.len() as u32;
        for (x, y, uv) in [
            (left, top, cell.uv_min),
            (left + size.x, top, Vec2::new(cell.uv_max.x, cell.uv_min.y)),
            (left + size.x, top - size.y, cell.uv_max),
            (left, top - size.y, Vec2::new(cell.uv_min.x, cell.uv_max.y)),
        ] {
            positions.push((point + right * x + up * y).to_array());
            normals.push(to_camera.to_array());
            uvs.push(uv.to_array());
        }
        indices.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
    }

    if let Some(mut mesh) = meshes.get_mut(&batch.0) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        mesh.insert_indices(Indices::U32(indices));
    }
}
