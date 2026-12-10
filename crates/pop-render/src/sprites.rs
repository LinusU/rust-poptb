//! People, drawn with the original sprites.
//!
//! The animation tables describe each frame as a stack of sprites (body,
//! tribe colours, outfit). At level load every frame we need is composed
//! once into an atlas. Each rendered frame, one mesh holding a camera-facing
//! quad per person is rebuilt from the world state; that is the whole cost
//! of a few hundred animated figures.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::ImageSampler;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pop_assets::GameDir;
use pop_assets::anim::{Animations, Frame, Outfit};
use pop_assets::palette::Palette;
use pop_assets::sprite::{SpriteBank, SpriteImage};
use pop_world::{FULL_TURN, Order, Person, PersonKind, State, Thing, ThingClass, World};

use crate::GameWorld;
use crate::globe::{HEIGHT_UNITS_PER_CELL, MODEL_UNITS_PER_CELL, ViewFocus, cells_of};
use crate::land_field::RenderLand;

/// World units covered by one sprite pixel. Chosen so that a brave stands
/// about a third as tall as a small hut, as in the original.
const UNITS_PER_PIXEL: f32 = 7.5;
/// Animation frames shown per second.
const FRAMES_PER_SECOND: f32 = 8.0;
pub(crate) const ATLAS_WIDTH: usize = 1024;
const PADDING: usize = 2;

// First sequence of the eight (one per view direction) of each animation.
// The followers' are the same for every kind, as the original's table of
// animations by kind has it; the outfit is layered over them.
const ANIM_WILD_STAND: usize = 8;
const ANIM_WILD_WALK: usize = 0;
/// A wild man in an angel's claws (group 12 of his model). The others of
/// his groups but standing and walking are none (`0xffff`): he is shown
/// standing when he does anything else.
const ANIM_WILD_CARRIED: usize = 248;
const ANIM_FOLLOWER_STAND: usize = 48;
const ANIM_FOLLOWER_WALK: usize = 40;
/// Standing and walking with wood in its arms.
const ANIM_FOLLOWER_HOLD: usize = 80;
const ANIM_FOLLOWER_CARRY: usize = 72;
/// Swinging at a building under way or a tree.
const ANIM_FOLLOWER_WORK: usize = 88;
/// Crouched, digging at a corner of the ground to level it.
const ANIM_FOLLOWER_DIG: usize = 96;
/// Kneeling to a stone head or at a vault (group 3, as `0x43bcc0` sets).
const ANIM_FOLLOWER_WORSHIP: usize = 64;
/// Hand to hand with another (group 11, as a fight's turn `0x518630`
/// sets).
const ANIM_FOLLOWER_FIGHT: usize = 128;
/// Listening to a preacher (group 13, state 23, `0x4d83b0`).
const ANIM_FOLLOWER_LISTEN: usize = 144;
/// Celebrating (group 25, state 41, `0x4e0af0`).
const ANIM_FOLLOWER_CELEBRATE: usize = 416;
/// Struggling in an angel's claws (group 12, state 40, `0x4e0760`).
const ANIM_FOLLOWER_CARRIED: usize = 152;
/// A preacher kneeling, preaching, and now and then raising his arms or
/// waving as he preaches (set by `0x43a4d0` straight from rows `0x5f`
/// and `0x61` to `0x63` of `0x5a6858`).
const ANIM_FOLLOWER_KNEEL: usize = 160;
const ANIM_FOLLOWER_PREACH: usize = 168;
const ANIM_FOLLOWER_RAISE: usize = 176;
const ANIM_FOLLOWER_WAVE: usize = 184;
/// Followed by the same for the red, yellow and green shamans.
const ANIM_SHAMAN_STAND: usize = 648;
/// As with standing, the blue shaman's, then the others'.
const ANIM_SHAMAN_WALK: usize = 616;
/// Casting (state 22, row `0x6d` of `0x5a6858` as its entry sets), the
/// same way round.
const ANIM_SHAMAN_CAST: usize = 520;

/// Who a sprite depicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Figure {
    Wild,
    Follower { tribe: u8, outfit: Option<Outfit> },
    Shaman { tribe: u8 },
}

impl Figure {
    pub fn of(thing: &Thing) -> Option<Self> {
        let ThingClass::Person(kind) = thing.class else {
            return None;
        };
        let tribe = thing.tribe.map(|t| t.index() as u8);
        Some(match (kind, tribe) {
            (PersonKind::Wild, _) | (_, None) => Figure::Wild,
            (PersonKind::Shaman, Some(tribe)) => Figure::Shaman { tribe },
            (kind, Some(tribe)) => Figure::Follower {
                tribe,
                outfit: match kind {
                    PersonKind::Warrior => Some(Outfit::Warrior),
                    PersonKind::Preacher => Some(Outfit::Preacher),
                    PersonKind::Spy => Some(Outfit::Spy),
                    PersonKind::Firewarrior => Some(Outfit::Firewarrior),
                    _ => None,
                },
            },
        })
    }

    fn all() -> Vec<Figure> {
        let mut all = vec![Figure::Wild];
        for tribe in 0..4 {
            all.push(Figure::Shaman { tribe });
            all.push(Figure::Follower {
                tribe,
                outfit: None,
            });
            for outfit in [
                Outfit::Warrior,
                Outfit::Preacher,
                Outfit::Spy,
                Outfit::Firewarrior,
            ] {
                all.push(Figure::Follower {
                    tribe,
                    outfit: Some(outfit),
                });
            }
        }
        all
    }

    /// (first sequence, tribe for layering, outfit), or none for what it
    /// is not drawn doing.
    fn animation(self, action: Action) -> Option<(usize, u8, Option<Outfit>)> {
        Some(match (self, action) {
            (Figure::Wild, Action::Stand) => (ANIM_WILD_STAND, 0, None),
            (Figure::Wild, Action::Walk) => (ANIM_WILD_WALK, 0, None),
            (Figure::Wild, Action::Carried) => (ANIM_WILD_CARRIED, 0, None),
            (Figure::Follower { tribe, outfit }, action) => (
                match action {
                    Action::Stand => ANIM_FOLLOWER_STAND,
                    Action::Walk => ANIM_FOLLOWER_WALK,
                    Action::Hold => ANIM_FOLLOWER_HOLD,
                    Action::Carry => ANIM_FOLLOWER_CARRY,
                    Action::Work => ANIM_FOLLOWER_WORK,
                    Action::Dig => ANIM_FOLLOWER_DIG,
                    Action::Worship => ANIM_FOLLOWER_WORSHIP,
                    Action::Fight => ANIM_FOLLOWER_FIGHT,
                    Action::Listen => ANIM_FOLLOWER_LISTEN,
                    Action::Celebrate => ANIM_FOLLOWER_CELEBRATE,
                    Action::Carried => ANIM_FOLLOWER_CARRIED,
                    Action::Kneel => ANIM_FOLLOWER_KNEEL,
                    Action::Preach => ANIM_FOLLOWER_PREACH,
                    Action::Raise => ANIM_FOLLOWER_RAISE,
                    Action::Wave => ANIM_FOLLOWER_WAVE,
                    // Only a shaman casts.
                    Action::Cast => return None,
                },
                tribe,
                outfit,
            ),
            (_, Action::Hold | Action::Carry | Action::Work | Action::Dig) => return None,
            (
                _,
                Action::Worship
                | Action::Fight
                | Action::Listen
                | Action::Celebrate
                | Action::Carried
                | Action::Kneel
                | Action::Preach
                | Action::Raise
                | Action::Wave,
            ) => return None,
            (Figure::Shaman { tribe }, Action::Cast) => {
                (ANIM_SHAMAN_CAST + 8 * tribe as usize, 0, None)
            }
            (Figure::Wild, Action::Cast) => return None,
            (Figure::Shaman { tribe }, Action::Stand) => {
                (ANIM_SHAMAN_STAND + 8 * tribe as usize, 0, None)
            }
            (Figure::Shaman { tribe }, Action::Walk) => {
                (ANIM_SHAMAN_WALK + 8 * tribe as usize, 0, None)
            }
        })
    }
}

/// What a figure is shown doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Stand,
    Walk,
    /// Standing and walking with wood.
    Hold,
    Carry,
    Work,
    Dig,
    Worship,
    Fight,
    Listen,
    Celebrate,
    Carried,
    Kneel,
    Preach,
    Raise,
    Wave,
    Cast,
}

impl Action {
    const ALL: [Action; 16] = [
        Action::Stand,
        Action::Walk,
        Action::Hold,
        Action::Carry,
        Action::Work,
        Action::Dig,
        Action::Worship,
        Action::Fight,
        Action::Listen,
        Action::Celebrate,
        Action::Carried,
        Action::Kneel,
        Action::Preach,
        Action::Raise,
        Action::Wave,
        Action::Cast,
    ];

    /// At work on a building, as the original shows it, or else walking
    /// while it moves under its own steam and standing otherwise, with
    /// wood in its arms if it carries any.
    fn of(world: &World, thing: &Thing) -> Self {
        if let Some(work) = thing
            .person
            .as_ref()
            .and_then(|person| working(world, person))
        {
            return work;
        }
        let walking = thing.motion.is_some_and(|motion| motion.speed > 0);
        if let Some(person) = thing.person.as_ref() {
            match person.state {
                State::MELEE => return Action::Fight,
                State::CELEBRATING => return Action::Celebrate,
                State::CARRIED => return Action::Carried,
                State(23) => return Action::Listen,
                State::CASTING if thing.class == ThingClass::Person(PersonKind::Shaman) => {
                    return Action::Cast;
                }
                _ => {}
            }
            if !walking
                && person.state == State::UNDER_ORDERS
                && matches!(person.order(), Some(Order::Worship(_) | Order::Pray(_)))
            {
                return Action::Worship;
            }
            if let Some(action) = preaching(thing, person, walking) {
                return action;
            }
        }
        let wood = thing.person.as_ref().is_some_and(|person| person.wood > 0);
        match (walking, wood) {
            (true, false) => Action::Walk,
            (false, false) => Action::Stand,
            (true, true) => Action::Carry,
            (false, true) => Action::Hold,
        }
    }
}

/// How a preacher kneeling or preaching is shown (`0x4df140`: under an
/// order to preach, past going to his spot, standing still): as the
/// simulation last set his drawing.
fn preaching(thing: &Thing, person: &Person, walking: bool) -> Option<Action> {
    let ThingClass::Person(PersonKind::Preacher) = thing.class else {
        return None;
    };
    if walking
        || !matches!(person.state, State::UNDER_ORDERS | State(33))
        || !matches!(
            person.order(),
            Some(Order::Preach(_) | Order::PreachFrom(_) | Order::PreachHere(_))
        )
        || person.stage <= 1
    {
        return None;
    }
    Some(match person.anim as usize {
        ANIM_FOLLOWER_KNEEL => Action::Kneel,
        ANIM_FOLLOWER_RAISE => Action::Raise,
        ANIM_FOLLOWER_WAVE => Action::Wave,
        _ => Action::Preach,
    })
}

/// How one under an order to build is shown at work, by the stage and
/// activity of the order: digging at a corner as it levels the ground
/// (stage 8, activity 28), cutting a tree for wood (stage 7, activity
/// 4) or waiting by a building under way (stage 2, activity 4), which
/// the original shows swinging at it.
fn working(world: &World, person: &Person) -> Option<Action> {
    let Some(Order::Build(shape)) = person.order() else {
        return None;
    };
    if person.state != State::UNDER_ORDERS {
        return None;
    }
    let begun = || {
        world
            .things
            .get(shape)
            .and_then(|shape| shape.shape.as_ref())
            .is_some_and(|shape| shape.building.is_some())
    };
    match (person.stage, person.activity) {
        (8, 28) => Some(Action::Dig),
        (7, 4) if person.wood == 0 => Some(Action::Work),
        (2, 4) if begun() => Some(Action::Work),
        _ => None,
    }
}

/// One composed frame in the atlas.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cell {
    pub(crate) uv_min: Vec2,
    pub(crate) uv_max: Vec2,
    /// Pixel offset of the left edge from the point the figure stands on.
    pub(crate) left: f32,
    /// Pixel height of the top edge above that point.
    pub(crate) top: f32,
    pub(crate) size: Vec2,
}

#[derive(Resource)]
pub struct SpriteAtlas {
    pub material: Handle<StandardMaterial>,
    /// Frames per figure, what it does and view direction.
    frames: HashMap<(Figure, Action), [Vec<Cell>; 8]>,
}

impl SpriteAtlas {
    pub fn build(
        game: &GameDir,
        palette: &Palette,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> pop_assets::Result<Self> {
        let bank = SpriteBank::load(game, "data/hspr0-0.dat")?;
        let anims = Animations::load(game)?;
        let mut decoded: HashMap<usize, Option<SpriteImage>> = HashMap::new();
        let mut packer = Packer::default();
        let mut frames = HashMap::new();

        for (figure, action) in Figure::all()
            .into_iter()
            .flat_map(|figure| Action::ALL.map(|action| (figure, action)))
        {
            let Some((first, tribe, outfit)) = figure.animation(action) else {
                continue;
            };
            let mut directions: [Vec<Cell>; 8] = Default::default();
            for (direction, cells) in directions.iter_mut().enumerate() {
                let Some(sequence) = anims.sequences.get(first + direction) else {
                    continue;
                };
                for frame in sequence {
                    if let Some(cell) = compose(
                        frame,
                        tribe,
                        outfit,
                        &bank,
                        palette,
                        &mut decoded,
                        &mut packer,
                    ) {
                        cells.push(cell);
                    }
                }
            }
            frames.insert((figure, action), directions);
        }

        let (pixels, height) = packer.finish();
        for cells in frames.values_mut().flat_map(|d| d.iter_mut()).flatten() {
            let scale = Vec2::new(1.0 / ATLAS_WIDTH as f32, 1.0 / height as f32);
            cells.uv_min *= scale;
            cells.uv_max *= scale;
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
            alpha_mode: AlphaMode::Mask(0.5),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        Ok(Self { material, frames })
    }
}

/// Stacks a frame's sprites into the atlas.
fn compose(
    frame: &Frame,
    tribe: u8,
    outfit: Option<Outfit>,
    bank: &SpriteBank,
    palette: &Palette,
    decoded: &mut HashMap<usize, Option<SpriteImage>>,
    packer: &mut Packer,
) -> Option<Cell> {
    let layers: Vec<_> = frame.layers(tribe, outfit).collect();
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for element in &layers {
        let image = decoded
            .entry(element.sprite)
            .or_insert_with(|| bank.decode(element.sprite));
        let Some(image) = image else { continue };
        x0 = x0.min(element.x as i32);
        y0 = y0.min(element.y as i32);
        x1 = x1.max(element.x as i32 + image.width as i32);
        y1 = y1.max(element.y as i32 + image.height as i32);
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let (ox, oy) = packer.allocate(w, h);
    for element in &layers {
        let Some(Some(image)) = decoded.get(&element.sprite) else {
            continue;
        };
        for y in 0..image.height {
            for x in 0..image.width {
                let sx = if element.flip_x {
                    image.width - 1 - x
                } else {
                    x
                };
                let sy = if element.flip_y {
                    image.height - 1 - y
                } else {
                    y
                };
                if !image.mask[sy * image.width + sx] {
                    continue;
                }
                let c = palette.rgb(image.pixels[sy * image.width + sx]);
                let px = ox + (element.x as i32 - x0) as usize + x;
                let py = oy + (element.y as i32 - y0) as usize + y;
                packer.put(px, py, [c[0], c[1], c[2], 255]);
            }
        }
    }
    Some(Cell {
        uv_min: Vec2::new(ox as f32, oy as f32),
        uv_max: Vec2::new((ox + w) as f32, (oy + h) as f32),
        left: x0 as f32,
        top: -y0 as f32,
        size: Vec2::new(w as f32, h as f32),
    })
}

/// A simple shelf packer over a growing RGBA image.
#[derive(Default)]
pub(crate) struct Packer {
    pixels: Vec<u8>,
    x: usize,
    y: usize,
    shelf: usize,
}

impl Packer {
    pub(crate) fn allocate(&mut self, w: usize, h: usize) -> (usize, usize) {
        if self.x + w + PADDING > ATLAS_WIDTH {
            self.x = 0;
            self.y += self.shelf + PADDING;
            self.shelf = 0;
        }
        let at = (self.x + PADDING / 2, self.y + PADDING / 2);
        self.x += w + PADDING;
        self.shelf = self.shelf.max(h);
        let needed = (self.y + self.shelf + PADDING) * ATLAS_WIDTH * 4;
        if self.pixels.len() < needed {
            self.pixels.resize(needed, 0);
        }
        at
    }

    pub(crate) fn put(&mut self, x: usize, y: usize, rgba: [u8; 4]) {
        let at = (y * ATLAS_WIDTH + x) * 4;
        self.pixels[at..at + 4].copy_from_slice(&rgba);
    }

    pub(crate) fn finish(mut self) -> (Vec<u8>, usize) {
        let height = (self.y + self.shelf + PADDING).next_multiple_of(4).max(4);
        self.pixels.resize(height * ATLAS_WIDTH * 4, 0);
        (self.pixels, height)
    }
}

#[derive(Component)]
pub struct SpriteBatch;

pub fn spawn_sprite_batch(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    atlas: &SpriteAtlas,
) -> Entity {
    spawn_batch(commands, meshes, atlas.material.clone(), SpriteBatch)
}

/// An empty mesh of quads, rebuilt every frame, drawn with a material.
pub(crate) fn spawn_batch(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    marker: impl Component,
) -> Entity {
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new())
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, Vec::<[f32; 2]>::new())
    .with_inserted_indices(Indices::U32(Vec::new()));
    commands
        .spawn((
            marker,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            NoFrustumCulling,
        ))
        .id()
}

/// A stable pseudo-random number in 0..1 per thing.
pub(crate) fn scatter(id: u32, salt: u32) -> f32 {
    let mut h = id.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65536.0
}

/// Rebuilds the quads of every person.
pub fn update_sprites(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    atlas: Option<Res<SpriteAtlas>>,
    time: Res<Time>,
    camera: Query<&Transform, With<Camera3d>>,
    batch: Query<&Mesh3d, With<SpriteBatch>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Some(atlas), Ok(camera), Ok(batch)) = (atlas, camera.single(), batch.single()) else {
        return;
    };
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let pixel = UNITS_PER_PIXEL / MODEL_UNITS_PER_CELL;

    for thing in world.0.things().filter(|thing| !thing.dormant) {
        let Some(figure) = Figure::of(thing) else {
            continue;
        };
        let Some(directions) = atlas
            .frames
            .get(&(figure, Action::of(&world.0, thing)))
            .or_else(|| atlas.frames.get(&(figure, Action::Stand)))
        else {
            continue;
        };
        let cells = cells_of(thing.pos);
        // One aboard a vehicle, getting out of one or thrown is drawn
        // where it is in the air, never below the ground or the sea.
        let ground = land.height_at(cells).max(0.0);
        let height = (thing.height as f32 / HEIGHT_UNITS_PER_CELL).max(ground);
        let (foot, upright) = focus.place(cells, height);
        let up = upright * Vec3::Y;

        // Which of the eight views of the figure the camera sees.
        let to_camera = camera.translation - foot;
        let to_camera = (to_camera - up * to_camera.dot(up)).normalize_or_zero();
        // Angle zero faces along z, a quarter turn along x.
        let angle = thing.angle as f32 / FULL_TURN as f32 * TAU;
        let facing = upright * Vec3::new(angle.sin(), 0.0, angle.cos());
        let turn = up.dot(to_camera.cross(facing)).atan2(to_camera.dot(facing));
        let direction = ((turn / (TAU / 8.0)).round() as i32).rem_euclid(8) as usize;
        let frames = &directions[direction];
        if frames.is_empty() {
            continue;
        }
        let clock = time.elapsed_secs() * FRAMES_PER_SECOND + scatter(thing.id.0, 2) * 64.0;
        let cell = frames[clock as usize % frames.len()];

        let right = up.cross(to_camera).normalize_or_zero();
        let left = cell.left * pixel;
        let top = cell.top * pixel;
        let size = cell.size * pixel;
        let base = positions.len() as u32;
        let corners = [
            (left, top, cell.uv_min),
            (left + size.x, top, Vec2::new(cell.uv_max.x, cell.uv_min.y)),
            (left + size.x, top - size.y, cell.uv_max),
            (left, top - size.y, Vec2::new(cell.uv_min.x, cell.uv_max.y)),
        ];
        for (x, y, uv) in corners {
            positions.push((foot + right * x + up * y).to_array());
            // Lit like the ground they stand on, so that a crowd reads as
            // one evenly lit group rather than flickering with the camera.
            normals.push(up.to_array());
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
