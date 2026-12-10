//! Buildings laid out, and the one being placed, marked on the land as
//! the original marks them (`0x474ba0`, from the land's drawing,
//! `0x46d070`): each marked cell is drawn over with a tile of the style's
//! object textures, picked by which of the cells round it are marked too
//! so that together they show the plan's edge, and turned to fit.
//!
//! What is marked is for the game to say ([`Plans`]): the original marks
//! the cells of the shapes of the player's own tribe not yet begun (flag
//! `0x400` of the cell, its tribe in the low four bits of `0x0b`), and
//! while a building is being placed the cells it would cover (`0x80`),
//! those it may not cover tinted red (`0x100`), and its yard (`0x800`).

use std::collections::HashSet;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pop_assets::object_texture::{ObjectTextures, TILE_SIZE};
use pop_assets::palette::Palette;

use crate::ViewFocus;
use crate::land_field::RenderLand;

/// The first of the sixteen tiles of a plan's edge.
const FIRST_TILE: usize = 0x30;
/// The tile of a yard.
const YARD_TILE: usize = 0xf2;
/// The tiles, in the order of the sheet: the sixteen, then the yard's.
const SHEET_TILES: usize = 17;
const YARD: usize = 16;
/// Palette index of the texels that let the land show through.
const SEE_THROUGH: u8 = 0;
/// The tint of a cell a building may not cover (`0xffff2020`).
const UNFIT_TINT: [f32; 4] = [1.0, 0x20 as f32 / 255.0, 0x20 as f32 / 255.0, 1.0];
/// How far above the land the marks are drawn, in cells.
const LIFT: f32 = 0.02;

/// How a cell is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// A shape of the player's own tribe covers it.
    LaidOut,
    /// The building being placed would cover it, and may.
    Fits,
    /// The building being placed would cover it, and may not.
    Unfit,
    /// The yard of the building being placed, which faces the way given
    /// (0 to 3, a quarter turn each).
    Yard(u8),
}

/// The cells to mark this frame, set by the game.
#[derive(Resource, Default)]
pub struct Plans(pub Vec<((i32, i32), Mark)>);

/// The tiles and the material they are drawn with.
#[derive(Resource)]
pub struct PlanTiles {
    material: Handle<StandardMaterial>,
}

#[derive(Component)]
pub struct PlanBatch;

impl PlanTiles {
    /// The tiles of a style's object textures, in a sheet of one row.
    pub fn build(
        textures: &ObjectTextures,
        palette: &Palette,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Self {
        let width = SHEET_TILES * TILE_SIZE;
        let mut data = vec![0u8; width * TILE_SIZE * 4];
        for slot in 0..SHEET_TILES {
            let tile = if slot == YARD {
                YARD_TILE
            } else {
                FIRST_TILE + slot
            };
            for y in 0..TILE_SIZE {
                for x in 0..TILE_SIZE {
                    let index = textures.texel(tile, x, y);
                    let at = (y * width + slot * TILE_SIZE + x) * 4;
                    let [r, g, b] = palette.rgb(index);
                    let alpha = if index == SEE_THROUGH { 0 } else { 255 };
                    data[at..at + 4].copy_from_slice(&[r, g, b, alpha]);
                }
            }
        }
        let mut image = Image::new(
            Extent3d {
                width: width as u32,
                height: TILE_SIZE as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Nearest,
            min_filter: ImageFilterMode::Linear,
            ..default()
        });
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(images.add(image)),
            alpha_mode: AlphaMode::Mask(0.5),
            unlit: true,
            double_sided: true,
            cull_mode: None,
            depth_bias: 1.0,
            ..default()
        });
        Self { material }
    }

    pub fn spawn_batch(&self, commands: &mut Commands, meshes: &mut Assets<Mesh>) -> Entity {
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, Vec::<[f32; 2]>::new())
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, Vec::<[f32; 4]>::new())
        .with_inserted_indices(Indices::U32(Vec::new()));
        commands
            .spawn((
                PlanBatch,
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(self.material.clone()),
                NoFrustumCulling,
            ))
            .id()
    }
}

/// The tile (of the sixteen) and the quarter turns it is drawn with, for
/// a marked cell, from whether each cell round it is marked
/// (`0x474ba0`). Of the four beside it, bit 1 says the one before it
/// along z is not, 4 the one after, 2 the one after along x and 8 the one
/// before; with all four marked, the four on its corners are looked at
/// likewise: `0x10` before along both, `0x20` after along x and before
/// along z, `0x80` after along both, `0x40` before along x and after
/// along z.
pub fn tile_for(marked: impl Fn(i32, i32) -> bool) -> (u8, u8) {
    let unmarked = |dx: i32, dz: i32, bit: u8| if marked(dx, dz) { 0 } else { bit };
    let sides = unmarked(0, -1, 1) | unmarked(0, 1, 4) | unmarked(1, 0, 2) | unmarked(-1, 0, 8);
    let (turn, tile) = match sides {
        3 => (3, 6),
        5 => (1, 2),
        6 => (0, 6),
        7 => (1, 3),
        9 => (2, 6),
        10 => (0, 2),
        11 => (0, 3),
        12 => (1, 6),
        13 => (3, 3),
        14 => (2, 3),
        15 => (0, 7),
        1 => (2, 5),
        2 => (3, 5),
        4 => (0, 5),
        8 => (1, 5),
        _ => {
            let corners = unmarked(-1, -1, 0x10)
                | unmarked(1, -1, 0x20)
                | unmarked(1, 1, 0x80)
                | unmarked(-1, 1, 0x40);
            match corners {
                0x10 => (2, 4),
                0x20 => (3, 4),
                0x30 => (2, 0),
                0x40 => (1, 4),
                0x50 => (1, 0),
                0x80 => (0, 4),
                0xa0 => (3, 0),
                0xc0 => (0, 0),
                0xf0 => (0, 1),
                _ => (0, 0xf),
            }
        }
    };
    (tile, turn)
}

/// Where in a tile, 0 to 1 across, the corner of a cell `dx`, `dz` from
/// its first lands, turned a quarter `turn` times as the original's
/// table of corners for a triangle (`0x5a2f30`) turns it.
fn corner_uv(dx: f32, dz: f32, turn: u8) -> [f32; 2] {
    let (mut u, mut v) = (dx, 1.0 - dz);
    for _ in 0..turn & 3 {
        (u, v) = (1.0 - v, u);
    }
    [u, v]
}

/// Rebuilds the marks from [`Plans`].
pub fn update_plans(
    plans: Res<Plans>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    batches: Query<&Mesh3d, With<PlanBatch>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Ok(handle) = batches.single() else {
        return;
    };
    let wrap = |(x, z): (i32, i32)| (x.rem_euclid(128), z.rem_euclid(128));
    let laid_out: HashSet<(i32, i32)> = plans
        .0
        .iter()
        .filter(|(_, mark)| *mark == Mark::LaidOut)
        .map(|&(cell, _)| wrap(cell))
        .collect();
    let placing: HashSet<(i32, i32)> = plans
        .0
        .iter()
        .filter(|(_, mark)| matches!(mark, Mark::Fits | Mark::Unfit))
        .map(|&(cell, _)| wrap(cell))
        .collect();
    let yards: HashSet<(i32, i32)> = plans
        .0
        .iter()
        .filter(|(_, mark)| matches!(mark, Mark::Yard(_)))
        .map(|&(cell, _)| wrap(cell))
        .collect();
    let (mut positions, mut normals, mut uvs, mut colours, mut indices) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for &((x, z), mark) in &plans.0 {
        let cell = wrap((x, z));
        // The yard is drawn in place of the edge, and the cells of the
        // one being placed in place of those laid out.
        if !matches!(mark, Mark::Yard(_)) && yards.contains(&cell) {
            continue;
        }
        if mark == Mark::LaidOut && placing.contains(&cell) {
            continue;
        }
        let set = match mark {
            Mark::LaidOut => &laid_out,
            _ => &placing,
        };
        let (slot, turn) = match mark {
            // The yard's marker is turned with the building (`0x474ba0`:
            // the first triangle's corners turned `5 - facing`, one more on
            // a cell not folded, the second's two more than the first's).
            Mark::Yard(facing) => (YARD, 2u8.wrapping_sub(facing) & 3),
            _ => {
                let (tile, turn) =
                    tile_for(|dx, dz| set.contains(&wrap((cell.0 + dx, cell.1 + dz))));
                (tile as usize, turn)
            }
        };
        let colour = if mark == Mark::Unfit {
            UNFIT_TINT
        } else {
            [1.0; 4]
        };
        let first = positions.len() as u32;
        for (dx, dz) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let cells = Vec2::new(x as f32 + dx, z as f32 + dz);
            let (at, rotation) = focus.place(cells, land.height_at(cells).max(0.0) + LIFT);
            positions.push(at.to_array());
            normals.push((rotation * Vec3::Y).to_array());
            let [u, v] = corner_uv(dx, dz, turn);
            uvs.push([(slot as f32 + u) / SHEET_TILES as f32, v]);
            colours.push(colour);
        }
        indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
    if let Some(mut mesh) = meshes.get_mut(&handle.0) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
        mesh.insert_indices(Indices::U32(indices));
    }
}
