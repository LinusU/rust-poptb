//! The original 3D models (buildings, trees, monuments, vehicles) as Bevy
//! meshes, textured from the style's object texture bank.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pop_assets::object_texture::{ObjectTextures, TILE_COUNT, TILE_SIZE};
use pop_assets::object3d::{Face, Model};
use pop_assets::palette::Palette;

use crate::globe::MODEL_UNITS_PER_CELL;
use crate::style::srgb_to_linear;
use crate::texture_util::mip_chain;

/// Each original texel becomes this many atlas texels, which keeps texel
/// edges reasonably crisp under linear filtering.
const TEXEL_SCALE: usize = 2;
/// Border of repeated edge texels around each tile, so that filtering and
/// mip mapping never bleed in a neighbouring tile.
const GUTTER: usize = 16;
const CELL: usize = TILE_SIZE * TEXEL_SCALE + 2 * GUTTER;
const ATLAS_COLS: usize = 16;
/// One extra, plain white tile for faces without a texture.
const WHITE_TILE: usize = TILE_COUNT;
const ATLAS_ROWS: usize = (TILE_COUNT + 1).div_ceil(ATLAS_COLS);
const ATLAS_WIDTH: usize = ATLAS_COLS * CELL;
const ATLAS_HEIGHT: usize = ATLAS_ROWS * CELL;
/// The gutter shrinks to a single texel at the last of these.
const MIP_LEVELS: u32 = 5;

/// Palette index that marks see-through texels.
const CUTOUT_INDEX: u8 = 0;
/// A tile is a cut-out if more than one in this many texels is see-through.
const CUTOUT_MIN_SHARE_INVERSE: usize = 8;

/// Model coordinates are world units once multiplied by `scale / this`.
const MODEL_SCALE_UNIT: f32 = 160.0;

/// Builds the texture atlas for a style.
pub fn object_atlas(textures: &ObjectTextures, palette: &Palette) -> Image {
    let mut data = vec![255u8; ATLAS_WIDTH * ATLAS_HEIGHT * 4];
    for tile in 0..TILE_COUNT {
        // Fences, ropes and the like are cut out of their tile with palette
        // index 0. Which faces the original drew that way is not known yet;
        // tiles that are largely index 0 are taken to be cut-outs.
        let mut keyed = 0;
        let mut solid_sum = [0u32; 3];
        for y in 0..TILE_SIZE {
            for x in 0..TILE_SIZE {
                let index = textures.texel(tile, x, y);
                if index == CUTOUT_INDEX {
                    keyed += 1;
                } else {
                    let c = palette.rgb(index);
                    for k in 0..3 {
                        solid_sum[k] += c[k] as u32;
                    }
                }
            }
        }
        let texels = TILE_SIZE * TILE_SIZE;
        let cutout = keyed * CUTOUT_MIN_SHARE_INVERSE > texels && keyed < texels;
        // Transparent texels take the tile's average colour so that
        // filtering does not darken the edges of what remains.
        let fill = solid_sum.map(|v| (v / (texels - keyed).max(1) as u32) as u8);

        let (ox, oy) = (tile % ATLAS_COLS * CELL, tile / ATLAS_COLS * CELL);
        for y in 0..CELL {
            for x in 0..CELL {
                let tx = (x.saturating_sub(GUTTER) / TEXEL_SCALE).min(TILE_SIZE - 1);
                let ty = (y.saturating_sub(GUTTER) / TEXEL_SCALE).min(TILE_SIZE - 1);
                let index = textures.texel(tile, tx, ty);
                let at = ((oy + y) * ATLAS_WIDTH + ox + x) * 4;
                if cutout && index == CUTOUT_INDEX {
                    data[at..at + 4].copy_from_slice(&[fill[0], fill[1], fill[2], 0]);
                } else {
                    data[at..at + 3].copy_from_slice(&palette.rgb(index));
                }
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: ATLAS_WIDTH as u32,
            height: ATLAS_HEIGHT as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = MIP_LEVELS;
    image.data = Some(mip_chain(data, ATLAS_WIDTH, ATLAS_HEIGHT, MIP_LEVELS, true));
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}

/// Atlas coordinate of texel position `(u, v)` (0..=32) within a tile.
fn atlas_uv(tile: usize, u: f32, v: f32) -> [f32; 2] {
    let (ox, oy) = (tile % ATLAS_COLS * CELL, tile / ATLAS_COLS * CELL);
    let x = (ox + GUTTER) as f32 + u.clamp(0.0, TILE_SIZE as f32) * TEXEL_SCALE as f32;
    let y = (oy + GUTTER) as f32 + v.clamp(0.0, TILE_SIZE as f32) * TEXEL_SCALE as f32;
    [x / ATLAS_WIDTH as f32, y / ATLAS_HEIGHT as f32]
}

/// Size of one model unit in cells.
pub fn model_scale(model: &Model) -> f32 {
    model.scale as f32 / MODEL_SCALE_UNIT / MODEL_UNITS_PER_CELL
}

/// Builds a flat shaded mesh, in cells, with its origin where the model
/// stands on the ground.
pub fn model_mesh(model: &Model, palette: &Palette) -> Mesh {
    model_mesh_of(model, palette, |_| true)
}

/// As [`model_mesh`], of only the faces `shown` keeps.
pub fn model_mesh_of(model: &Model, palette: &Palette, shown: impl Fn(&Face) -> bool) -> Mesh {
    let scale = model_scale(model);
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for face in model.faces.iter().filter(|face| shown(face)) {
        let corners: Vec<Vec3> = face
            .corners
            .iter()
            .filter_map(|c| model.points.get(c.point as usize))
            .map(|p| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) * scale)
            .collect();
        if corners.len() != face.corners.len() || corners.len() < 3 {
            continue;
        }
        let normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalize_or_zero();
        if normal == Vec3::ZERO {
            continue;
        }
        let textured = face.texture >= 0 && (face.texture as usize) < TILE_COUNT;
        let color = if textured {
            [1.0, 1.0, 1.0, 1.0]
        } else {
            let c = srgb_to_linear(palette.rgb(face.color as u8));
            [c.x, c.y, c.z, 1.0]
        };
        let base = positions.len() as u32;
        for (corner, position) in face.corners.iter().zip(&corners) {
            positions.push(position.to_array());
            normals.push(normal.to_array());
            colors.push(color);
            uvs.push(if textured {
                atlas_uv(face.texture as usize, corner.u, corner.v)
            } else {
                atlas_uv(WHITE_TILE, 16.0, 16.0)
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
        if corners.len() == 4 {
            indices.extend_from_slice(&[base, base + 2, base + 3]);
        }
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}
