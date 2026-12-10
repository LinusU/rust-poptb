//! Effects, shots and fires, drawn with the sprites of the effects bank
//! (`HFX20-0`); and plants and wood piles, with sprites of the bank of the
//! interface and things of the world (`hfx0-0`).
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
    /// Drawn solid and lit, from `hfx0-0`, with a frame chosen per thing
    /// rather than played; else glowing, from `HFX20-0`.
    solid: bool,
}

const fn look(first: usize, count: usize, scale: f32, centred: bool) -> Look {
    Look {
        first,
        count,
        scale,
        centred,
        solid: false,
    }
}

const fn solid(first: usize, count: usize) -> Look {
    Look {
        first,
        count,
        scale: 1.0,
        centred: false,
        solid: true,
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
/// The two kinds of plant (scenery models 7 and 8) and a wood pile
/// (model 11): the sprite their look names (the `u16` at `0x12` of the
/// model's row at `0x5a79a8`), from the table the original fills from
/// `hfx0-0` (`0x59df14`).
const PLANT_TALL: Look = solid(2, 1);
const PLANT_SMALL: Look = solid(3, 1);
const WOOD_PILE: Look = solid(23, 1);
/// What the editor shows for a trigger (a flag) and a discovery (an
/// "i"), when markers are shown.
const TRIGGER_MARK: Look = Look {
    scale: 2.0,
    ..solid(175, 1)
};
const DISCOVERY_MARK: Look = Look {
    scale: 2.0,
    ..solid(174, 1)
};
/// How far above the ground a marker is drawn, in cells.
const MARK_ABOVE: f32 = 2.6;

/// The sprites of `hfx0-0` that are drawn in the world.
fn solid_sprite(index: usize) -> bool {
    matches!(index, 2 | 3 | 23) || (174..176).contains(&index)
}

/// Whether triggers and discoveries, unseen in the game, are marked as
/// an editor would.
#[derive(Resource, Default)]
pub struct ShowMarkers(pub bool);

/// How a thing is drawn from the sprite banks, if it is.
fn look_of(thing: &Thing, markers: bool) -> Option<Look> {
    if thing
        .building
        .is_some_and(|building| building.burning.is_some())
    {
        return Some(look(FLAMES.first, FLAMES.count, 2.0, false));
    }
    Some(match thing.class {
        ThingClass::Scenery(SceneryKind::Fire) => FLAMES,
        ThingClass::Scenery(SceneryKind::Plant(0)) => PLANT_TALL,
        ThingClass::Scenery(SceneryKind::Plant(_)) => PLANT_SMALL,
        ThingClass::Scenery(SceneryKind::WoodPile) => WOOD_PILE,
        ThingClass::Marker(6, 6) if markers => TRIGGER_MARK,
        ThingClass::Marker(6, 2) if markers => DISCOVERY_MARK,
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

/// One bank's sprites packed into a texture, with what draws them.
struct Sheet {
    material: Handle<StandardMaterial>,
    /// The sprites by their numbers in the bank; none for those not
    /// packed.
    cells: Vec<Option<Cell>>,
}

impl Sheet {
    fn build(
        bank: &SpriteBank,
        palette: &Palette,
        wanted: impl Fn(usize) -> bool,
        material: StandardMaterial,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Self {
        let mut packer = Packer::default();
        let mut cells = Vec::with_capacity(bank.len());
        for index in 0..bank.len() {
            let Some(image) = bank
                .decode(index)
                .filter(|image| wanted(index) && image.width * image.height > 0)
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
            ..material
        });
        Self { material, cells }
    }
}

/// How a thing is drawn from the sprite banks, if it is.
#[derive(Resource)]
pub struct EffectAtlas {
    glowing: Sheet,
    solid: Sheet,
}

impl EffectAtlas {
    /// Both banks' colours are those of the base palette (`pal0-0`),
    /// not the level's.
    pub fn build(
        game: &GameDir,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> pop_assets::Result<Self> {
        let palette = Palette::parse(&game.read("data/pal0-0.dat")?)?;
        let effects = SpriteBank::load_with_table(game, "data/hfx20-0.dat", "data/hfx20-0.tab")?;
        let glowing = Sheet::build(
            &effects,
            &palette,
            |_| true,
            StandardMaterial {
                // Fire and light give off their own, and glow over what
                // is behind them.
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            },
            images,
            materials,
        );
        let world = SpriteBank::load(game, "data/hfx0-0.dat")?;
        let solid = Sheet::build(
            &world,
            &palette,
            solid_sprite,
            StandardMaterial {
                alpha_mode: AlphaMode::Mask(0.5),
                perceptual_roughness: 1.0,
                reflectance: 0.0,
                double_sided: true,
                cull_mode: None,
                ..default()
            },
            images,
            materials,
        );
        Ok(Self { glowing, solid })
    }
}

/// The quads of one sheet: solid or glowing.
#[derive(Component)]
pub struct EffectBatch {
    solid: bool,
}

pub fn spawn_effect_batches(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    atlas: &EffectAtlas,
) -> [Entity; 2] {
    [false, true].map(|solid| {
        let sheet = if solid { &atlas.solid } else { &atlas.glowing };
        crate::sprites::spawn_batch(
            commands,
            meshes,
            sheet.material.clone(),
            EffectBatch { solid },
        )
    })
}

/// The quads of one batch, as they are built.
#[derive(Default)]
struct Quads {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

/// Rebuilds the quads of every effect, shot and fire.
pub fn update_effects(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    atlas: Option<Res<EffectAtlas>>,
    markers: Res<ShowMarkers>,
    time: Res<Time>,
    camera: Query<&Transform, With<Camera3d>>,
    batches: Query<(&Mesh3d, &EffectBatch)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Some(atlas), Ok(camera)) = (atlas, camera.single()) else {
        return;
    };
    let mut glowing = Quads::default();
    let mut solid = Quads::default();

    for thing in world.0.things().filter(|thing| !thing.dormant) {
        let Some(look) = look_of(thing, markers.0) else {
            continue;
        };
        let (sheet, quads) = if look.solid {
            (&atlas.solid, &mut solid)
        } else {
            (&atlas.glowing, &mut glowing)
        };
        let frame = if look.solid {
            (scatter(thing.id.0, 9) * look.count as f32) as usize
        } else {
            (time.elapsed_secs() * FRAMES_PER_SECOND + scatter(thing.id.0, 5) * 64.0) as usize
        };
        let Some(Some(cell)) = sheet.cells.get(look.first + frame % look.count) else {
            continue;
        };
        let cells = cells_of(thing.pos);
        let ground = land.height_at(cells).max(0.0);
        // What flies is drawn where it is in the air.
        let height = (thing.height as f32 / HEIGHT_UNITS_PER_CELL).max(ground);
        // A marker stands above whatever is on it: a trigger is often
        // under a stone head.
        let height = if matches!(thing.class, ThingClass::Marker(6, 2 | 6)) {
            height + MARK_ABOVE
        } else {
            height
        };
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
        let point = if look.solid {
            point
        } else {
            point + to_camera * 0.2
        };
        let base = quads.positions.len() as u32;
        for (x, y, uv) in [
            (left, top, cell.uv_min),
            (left + size.x, top, Vec2::new(cell.uv_max.x, cell.uv_min.y)),
            (left + size.x, top - size.y, cell.uv_max),
            (left, top - size.y, Vec2::new(cell.uv_min.x, cell.uv_max.y)),
        ] {
            quads
                .positions
                .push((point + right * x + up * y).to_array());
            // What is lit faces up, as the ground under it does.
            let normal = if look.solid { up } else { to_camera };
            quads.normals.push(normal.to_array());
            quads.uvs.push(uv.to_array());
        }
        quads
            .indices
            .extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
    }

    for (handle, batch) in &batches {
        let quads = std::mem::take(if batch.solid {
            &mut solid
        } else {
            &mut glowing
        });
        if let Some(mut mesh) = meshes.get_mut(&handle.0) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, quads.positions);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, quads.normals);
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, quads.uvs);
            mesh.insert_indices(Indices::U32(quads.indices));
        }
    }
}
