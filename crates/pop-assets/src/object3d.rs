//! 3D models: `objects/objs0-N.dat`, `pnts0-N.dat` and `facs0-N.dat`.
//!
//! A bank holds every model (huts, trees, towers, boats...). `objs` is a
//! table of 54 byte headers which index (1-based) into the shared point
//! (`pnts`, three `i16`) and face (`facs`, 60 bytes) tables.

use crate::reader::Reader;
use crate::{GameDir, Result, format_err};

const OBJECT_SIZE: usize = 54;
const FACE_SIZE: usize = 60;
const POINT_SIZE: usize = 6;

/// Texture coordinates are 16.16 fixed point texels.
const UV_UNIT: f32 = 65536.0;

#[derive(Debug, Clone, Copy)]
pub struct Corner {
    /// Index into [`Model::points`].
    pub point: u16,
    /// Texture coordinate in texels.
    pub u: f32,
    pub v: f32,
}

#[derive(Debug, Clone)]
pub struct Face {
    /// Which texture of the style's texture bank, or negative for none.
    pub texture: i16,
    pub flags: i16,
    pub flags2: u8,
    /// Palette index for untextured faces.
    pub color: u16,
    /// Three or four corners.
    pub corners: Vec<Corner>,
}

#[derive(Debug, Clone)]
pub struct Model {
    /// Position in the bank; the game refers to models by this.
    pub index: usize,
    pub flags: u16,
    pub scale: u32,
    pub points: Vec<[i16; 3]>,
    pub faces: Vec<Face>,
    /// Least x, y and z of the points.
    pub min: [i16; 3],
    /// Greatest x, y and z of the points.
    pub max: [i16; 3],
    /// For each of the four facings, the footprint in `SHAPES.DAT`.
    pub footprints: [u8; 4],
    /// Shifts the model on its footprint; zero for most.
    pub offset: [i16; 3],
    /// Where its faces begin among all the bank's faces.
    pub first_face: usize,
}

#[derive(Debug, Clone)]
pub struct ModelBank {
    /// One entry per slot of the bank; empty slots are `None`.
    pub models: Vec<Option<Model>>,
}

impl ModelBank {
    /// The bank a level uses: the one it names, but not every number has
    /// a file, and the first bank stands in for those.
    pub fn load_for_level(game: &GameDir, bank: u8) -> Result<Self> {
        let has_file = game.exists(&format!("objects/objs0-{bank}.dat")) && bank != 1;
        Self::load(game, if has_file { bank } else { 0 })
    }

    pub fn load(game: &GameDir, bank: u8) -> Result<Self> {
        let objs = game.read(&format!("objects/objs0-{bank}.dat"))?;
        let pnts = game.read(&format!("objects/pnts0-{bank}.dat"))?;
        let facs = game.read(&format!("objects/facs0-{bank}.dat"))?;
        Self::parse(&objs, &pnts, &facs)
    }

    pub fn parse(objs: &[u8], pnts: &[u8], facs: &[u8]) -> Result<Self> {
        let point_count = pnts.len() / POINT_SIZE;
        let face_count = facs.len() / FACE_SIZE;
        let mut models = Vec::new();
        for (index, header) in objs.chunks_exact(OBJECT_SIZE).enumerate() {
            let mut r = Reader::new(header);
            let flags = r.u16();
            let num_faces = r.u16() as usize;
            let num_points = r.u16() as usize;
            r.skip(2 + 4);
            let scale = r.u32();
            let face_start = r.u32() as usize;
            let face_end = r.u32() as usize;
            let point_start = r.u32() as usize;
            let point_end = r.u32() as usize;
            let min = [r.i16(), r.i16(), r.i16()];
            let max = [r.i16(), r.i16(), r.i16()];
            let footprints = [r.u8(), r.u8(), r.u8(), r.u8()];
            let offset = [r.i16(), r.i16(), r.i16()];
            if num_faces == 0 || num_points == 0 || face_start == 0 || point_start == 0 {
                models.push(None);
                continue;
            }
            if face_end < face_start
                || point_end < point_start
                || face_end - 1 > face_count
                || point_end - 1 > point_count
            {
                return Err(format_err(
                    "object bank",
                    format!("model {index} out of range"),
                ));
            }

            let points: Vec<[i16; 3]> = (point_start - 1..point_end - 1)
                .map(|p| {
                    let mut r = Reader::at(pnts, p * POINT_SIZE);
                    [r.i16(), r.i16(), r.i16()]
                })
                .collect();

            let faces = (face_start - 1..face_end - 1)
                .map(|f| {
                    let mut r = Reader::at(facs, f * FACE_SIZE);
                    let color = r.u16();
                    let texture = r.i16();
                    let flags = r.i16();
                    let corner_count = (r.u8() as usize).clamp(3, 4);
                    r.skip(1);
                    let mut uv = [(0.0f32, 0.0f32); 4];
                    for c in &mut uv {
                        *c = (r.u32() as f32 / UV_UNIT, r.u32() as f32 / UV_UNIT);
                    }
                    let idx = [r.u16(), r.u16(), r.u16(), r.u16()];
                    r.skip(2 + 8 + 1);
                    let flags2 = r.u8();
                    let corners = (0..corner_count)
                        .map(|i| Corner {
                            point: idx[i],
                            u: uv[i].0,
                            v: uv[i].1,
                        })
                        .collect();
                    Face {
                        texture,
                        flags,
                        flags2,
                        color,
                        corners,
                    }
                })
                .collect();

            models.push(Some(Model {
                index,
                flags,
                scale,
                points,
                faces,
                min,
                max,
                footprints,
                offset,
                first_face: face_start - 1,
            }));
        }
        Ok(Self { models })
    }

    pub fn get(&self, index: usize) -> Option<&Model> {
        self.models.get(index).and_then(Option::as_ref)
    }

    /// The model the game knows by `index`. The game numbers models as the
    /// 158-model banks (`objs0-2` to `objs0-7`) do; the 194-model bank
    /// (`objs0-0`) holds the same models with others in between.
    pub fn game_model(&self, index: usize) -> Option<&Model> {
        if self.models.len() <= 160 {
            return self.get(index);
        }
        self.get(match index {
            0..=38 => index,
            39..=44 => index + 36,
            45..=50 => index + 37,
            51 => 90,
            52 => 89,
            156 => 94,
            157 => 19,
            _ => index + 38,
        })
    }
}
