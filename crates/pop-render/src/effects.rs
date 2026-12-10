//! Effects and shots, plants and wood piles, drawn with sprites of the
//! bank of the interface and things of the world (`hfx0-0`).
//!
//! The original gives most effects an animation of their own, a run of
//! sprites of `hfx0-0` (see "How a thing looks" in
//! `docs/original-engine.md`): each is played here as it plays it, from
//! when the effect is first seen. Those it hides are not drawn, and a
//! few have drawers of their own (Lightning's bolt, insects). What an
//! effect only does to the land or to people (raising it,
//! levelling it, a spell's unseen middle) is not drawn.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pop_assets::GameDir;
use pop_assets::land_style::LandStyle;
use pop_assets::palette::Palette;
use pop_assets::sprite::SpriteBank;
use pop_world::thing::{effect, shot};
use pop_world::{Effect, SceneryKind, Thing, ThingClass};

use crate::GameWorld;
use crate::globe::{HEIGHT_UNITS_PER_CELL, MODEL_UNITS_PER_CELL, ViewFocus, cells_of};
use crate::land_field::RenderLand;
use crate::sprites::{ATLAS_WIDTH, Cell, Packer, scatter};

/// World units covered by one pixel of an effect.
const UNITS_PER_PIXEL: f32 = 7.5;
/// Frames of an effect's own animation shown per second: the original
/// steps one on each frame it draws, about three a turn of the twelve a
/// second.
const OWN_FRAMES_PER_SECOND: f32 = 36.0;
/// How much of what is behind it a faint effect hides: the original's
/// see-through sprites are drawn at its alpha `0x5d570c`, 85 of 255.
const FAINT_SEEN: f32 = 85.0 / 255.0;

/// A run of frames of the bank, and how large it is drawn.
#[derive(Debug, Clone, Copy)]
struct Look {
    first: usize,
    count: usize,
    scale: f32,
    /// Its middle at the point, rather than its foot.
    centred: bool,
    /// Drawn solid and lit, from `hfx0-0`, with a frame chosen per thing
    /// rather than played.
    solid: bool,
    /// An effect's own animation, from `hfx0-0`, played from when it is
    /// first seen, and only once if so.
    own: Option<Plays>,
    /// Drawn see-through (bit `0x4000` of its look's flags, from byte 10
    /// of its look type's row): debris and puffs.
    faint: bool,
}

/// Whether an effect's own animation is played only once (its look's
/// first sprite between 1099 and 1304, unless the original's table at
/// `0x4ee5b5` keeps it going), after which it is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plays {
    Loops,
    Once,
}

const fn solid(first: usize, count: usize) -> Look {
    Look {
        first,
        count,
        scale: 1.0,
        centred: false,
        solid: true,
        own: None,
        faint: false,
    }
}

/// An effect's own animation: its look's first sprite, and how many
/// frames its look type has (byte 1 of its row at `0x5a6af8`).
const fn own(first: usize, count: usize, once: Plays) -> Look {
    Look {
        first,
        count,
        scale: 1.0,
        centred: false,
        solid: false,
        own: Some(once),
        faint: false,
    }
}

/// An effect's own animation drawn see-through, as debris and puffs
/// are.
const fn faint(first: usize, count: usize) -> Look {
    Look {
        faint: true,
        ..own(first, count, Plays::Loops)
    }
}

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

/// The sprites of `hfx0-0` that are drawn in the world as they are.
fn solid_sprite(index: usize) -> bool {
    matches!(index, 2 | 3 | 23) || (174..176).contains(&index)
}

/// The sprites of `hfx0-0` of effects' own animations.
fn own_sprite(index: usize) -> bool {
    (314..330).contains(&index)
        || (1099..1401).contains(&index)
        || (1441..1449).contains(&index)
        || (1584..1593).contains(&index)
}

/// The own animation of each effect seen in the recordings, by its model:
/// the look it shows there.
fn own_look(model: u8) -> Option<Look> {
    use Plays::{Loops, Once};
    Some(match model {
        effect::DEBRIS => faint(314, 4),
        effect::PUFF => faint(322, 4),
        effect::GLARE => own(1361, 8, Loops),
        effect::FLASH => own(1099, 9, Once),
        effect::BLOOD => own(1108, 12, Once),
        effect::FUNNEL => own(1136, 16, Loops),
        effect::GUST => own(1152, 8, Loops),
        effect::DUST => own(1160, 20, Loops),
        effect::HALO => own(1240, 8, Once),
        effect::SPARK => own(1288, 16, Loops),
        effect::TRAIL => own(1294, 6, Loops),
        effect::SHIMMER => own(1280, 8, Loops),
        effect::SPLASH => own(1304, 16, Once),
        effect::MOTE => own(1210, 14, Loops),
        effect::SMOKE => own(1385, 16, Loops),
        effect::SMOKE_FULL => own(1329, 16, Loops),
        effect::FOLLOWING => own(1120, 4, Loops),
        effect::MARK => own(1345, 16, Loops),
        effect::GLOW => own(1369, 16, Loops),
        // Not in the recordings: as their set-up gives them (`0x509c10`).
        effect::SCORCH => own(1180, 14, Once),
        effect::BLAZE => own(1194, 16, Once),
        effect::EMBER => own(1224, 16, Loops),
        effect::LEAVES => own(1584, 9, Loops),
        _ => return None,
    })
}

/// When each effect drawn with its own animation was first seen, in
/// seconds of the viewer's clock.
#[derive(Resource, Default)]
pub struct FirstSeen(std::collections::HashMap<pop_world::ThingId, f32>);

/// Whether triggers and discoveries, unseen in the game, are marked as
/// an editor would.
#[derive(Resource, Default)]
pub struct ShowMarkers(pub bool);

/// How a thing is drawn from the sprite banks, if it is.
fn look_of(thing: &Thing, markers: bool) -> Option<Look> {
    // A burning building's flames are the fires it sets at its
    // footprint's places, each drawn as a fire is.
    Some(match thing.class {
        ThingClass::Scenery(SceneryKind::Plant(0)) => PLANT_TALL,
        ThingClass::Scenery(SceneryKind::Plant(_)) => PLANT_SMALL,
        ThingClass::Scenery(SceneryKind::WoodPile) => WOOD_PILE,
        ThingClass::Marker(6, 6) if markers => TRIGGER_MARK,
        ThingClass::Marker(6, 2) if markers => DISCOVERY_MARK,
        ThingClass::Marker(8, model) => match model {
            // Its own animation, as the recordings show it.
            shot::BLAST => own(1123, 16, Plays::Loops),
            shot::FIRE => own(1120, 4, Plays::Loops),
            // A volcano's (`0x4bc500`), not in the recordings.
            shot::BOMB => own(1248, 4, Plays::Loops),
            shot::CINDER => own(1120, 4, Plays::Loops),
            _ => return None,
        },
        // Fading, debris and puffs show the four sprites after their
        // own, as the recordings do (state 4).
        ThingClass::Marker(7, model @ (effect::DEBRIS | effect::PUFF))
            if matches!(thing.effect, Some(Effect::Particle { fading: true, .. })) =>
        {
            let first = if model == effect::DEBRIS { 318 } else { 326 };
            faint(first, 4)
        }
        // A hut's sparkle as a brave is made has a look of its own.
        ThingClass::Marker(7, effect::SPARK)
            if matches!(thing.effect, Some(Effect::Sparkle { .. })) =>
        {
            own(1441, 8, Plays::Loops)
        }
        ThingClass::Marker(7, model) if let Some(look) = own_look(model) => look,
        // Any other effect is not drawn here: those the original hides
        // (bit `0x10` of the look's flags, with look 0: Kindling, a
        // burst, an impact, Blast, Lightning's wave, strike and bolt, a
        // vent, a whirlwind, a swarm) show only by what they make, and
        // Lightning's bolt and insects have drawers of their own.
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
    solid: Sheet,
    own: Sheet,
    faint: Sheet,
    /// The colour each shade tints a sprite with, from none on.
    tints: [Color; TINTED_SHADES],
    insect: Color,
    /// The colour a leg of Lightning's bolt is drawn in.
    streak: Color,
}

impl EffectAtlas {
    /// The bank's colours are those of the base palette (`pal0-0`),
    /// not the level's.
    pub fn build(
        game: &GameDir,
        style: &LandStyle,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> pop_assets::Result<Self> {
        let palette = Palette::parse(&game.read("data/pal0-0.dat")?)?;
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
        // Effects' own animations are drawn solid, but for those whose
        // look is see-through (record `0x51` of the original's sprites,
        // `0x4f95a0`, at its alpha). (The original also tints the others
        // by their shade, byte `0x3c`, through a table it builds as it
        // runs, `0x516270`: not followed.)
        let own_material = |alpha_mode, seen| StandardMaterial {
            base_color: Color::srgba(1.0, 1.0, 1.0, seen),
            alpha_mode,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        let own = Sheet::build(
            &world,
            &palette,
            own_sprite,
            own_material(AlphaMode::Mask(0.5), 1.0),
            images,
            materials,
        );
        let faint = Sheet::build(
            &world,
            &palette,
            own_sprite,
            own_material(AlphaMode::Blend, FAINT_SEEN),
            images,
            materials,
        );
        let tints = tints(game, style)?;
        let insect = nearest(&style.palette, INSECT_NEAR);
        let [r, g, b] = palette.rgb(STREAK_COLOUR);
        Ok(Self {
            solid,
            own,
            faint,
            tints,
            insect,
            streak: Color::srgb_u8(r, g, b),
        })
    }
}

/// The palette's colour nearest to one, as the original picks colours
/// for its interface (`0x526660`).
fn nearest(palette: &Palette, want: [u8; 3]) -> Color {
    let distance = |rgb: [u8; 3]| -> i32 {
        rgb.iter()
            .zip(want)
            .map(|(&a, b)| (a as i32 - b as i32).pow(2))
            .sum()
    };
    let best = (0..=255u8)
        .map(|index| palette.rgb(index))
        .min_by_key(|&rgb| distance(rgb))
        .unwrap_or(want);
    Color::srgb_u8(best[0], best[1], best[2])
}

/// How many shades, from none on, tint a sprite within the original's
/// table: the higher ones it uses (15) read past it.
const TINTED_SHADES: usize = 14;

/// The colour each shade tints a sprite with, as the original takes it
/// (`0x516270`): the level's palette's colour for what the style's
/// table (`al0-X.dat`, loaded at `0x87f000`) gives colour `0x82` in row
/// `0x2f` and 16 more for each shade.
fn tints(game: &GameDir, style: &LandStyle) -> pop_assets::Result<[Color; TINTED_SHADES]> {
    let c = char::from_digit(style.index as u32, 36).unwrap_or('0');
    let table = game.read(&format!("data/al0-{c}.dat"))?;
    Ok(std::array::from_fn(|shade| {
        let at = (0x2f + 16 * shade) * 256 + 0x82;
        let [r, g, b] = style.palette.rgb(table.get(at).copied().unwrap_or(0x82));
        Color::srgb_u8(r, g, b)
    }))
}

/// The shade an effect is tinted by (byte `0x3c`, from its look type's
/// row unless its turns set it), as the recordings show it: those not
/// here (shade 15, or -16 for one drawn see-through) are not tinted.
fn shade_of(thing: &Thing) -> Option<usize> {
    let ThingClass::Marker(7, model) = thing.class else {
        return None;
    };
    // A hut's sparkle, by its own look, is untinted (shade 15).
    if matches!(thing.effect, Some(Effect::Sparkle { .. })) {
        return None;
    }
    Some(match model {
        effect::SPARK | effect::TRAIL | effect::SPLASH | effect::HALO | effect::EMBER => 0,
        effect::DUST => 4,
        effect::FUNNEL | effect::GUST => 5,
        effect::MARK => 7,
        _ => return None,
    })
}

/// The palette's colour a leg of Lightning's bolt is drawn in (`0x2f`,
/// `0x46fc30`).
const STREAK_COLOUR: u8 = 0x2f;

/// Draws each leg of Lightning's bolt as the original does
/// (`0x46fc30`): a line from where it is to as far again as its reach,
/// where the next leg begins. (The original leaves it out of the drawing
/// of things, `0x8116` of its look, and puts the line on the frame's
/// list itself.)
pub fn draw_streaks(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    atlas: Option<Res<EffectAtlas>>,
    mut gizmos: Gizmos,
) {
    let Some(atlas) = atlas else {
        return;
    };
    for thing in world.0.things() {
        let Some(Effect::Streak { reach, .. }) = thing.effect else {
            continue;
        };
        let from = cells_of(thing.pos);
        let height = thing.height as f32 / HEIGHT_UNITS_PER_CELL;
        let to = from + Vec2::new(reach[0] as f32, reach[2] as f32) / UNITS_PER_CELL;
        let rise = reach[1] as f32 / HEIGHT_UNITS_PER_CELL;
        let (start, _) = focus.place(from, height);
        let (end, _) = focus.place(to, height + rise);
        gizmos.line(start, end, atlas.streak);
    }
}

/// How wide each of an insect's squares is drawn, in cells: the
/// original's are 7 pixels across (`0x46ae12`).
const INSECT_SIZE: f32 = 0.05;
/// How many lines fill each square.
const INSECT_LINES: usize = 8;
/// The colour an insect is drawn in: the original's is the palette's
/// nearest to this (`0x89c6f5`, picked by `0x42adc0` as the palette is
/// set), but for one turn in sixteen, by a draw from the seed of what is
/// only seen, its tribe's (`0x510f3a`), which is not followed.
const INSECT_NEAR: [u8; 3] = [0x0c, 0x0c, 0x0c];

/// Draws each insect as the original does (look type 26, drawer kind
/// 13, `0x46ef46`): a small square where it is and one at each of the
/// five places about it it keeps (`0x76`).
pub fn draw_insects(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    camera: Query<&Transform, With<Camera3d>>,
    atlas: Option<Res<EffectAtlas>>,
    mut gizmos: Gizmos,
) {
    let (Ok(camera), Some(atlas)) = (camera.single(), atlas) else {
        return;
    };
    let (right, up) = (
        camera.right() * INSECT_SIZE / 2.0,
        camera.up() * INSECT_SIZE / 2.0,
    );
    for thing in world.0.things() {
        let Some(Effect::Insect { about, .. }) = thing.effect else {
            continue;
        };
        let at = cells_of(thing.pos);
        let height = (thing.height as f32 / HEIGHT_UNITS_PER_CELL).max(land.height_at(at));
        let offsets = std::iter::once((0, 0)).chain(about.chunks(2).map(|p| (p[0], p[1])));
        for (dx, dz) in offsets {
            let place = at + Vec2::new(dx as f32, dz as f32) / UNITS_PER_CELL;
            let (point, _) = focus.place(place, height);
            // A filled square: lines across it, side to side.
            for step in 0..=INSECT_LINES {
                let along = up * (step as f32 * 2.0 / INSECT_LINES as f32 - 1.0);
                gizmos.line(point - right + along, point + right + along, atlas.insect);
            }
        }
    }
}

/// World units across a cell.
const UNITS_PER_CELL: f32 = pop_world::CELL_UNITS as f32;

/// Which sheet a batch of quads is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Solid,
    Own,
    Faint,
}

impl Look {
    fn kind(&self) -> Kind {
        if self.faint {
            Kind::Faint
        } else if self.own.is_some() {
            Kind::Own
        } else {
            Kind::Solid
        }
    }
}

impl EffectAtlas {
    fn sheet(&self, kind: Kind) -> &Sheet {
        match kind {
            Kind::Solid => &self.solid,
            Kind::Own => &self.own,
            Kind::Faint => &self.faint,
        }
    }
}

/// The quads of one sheet.
#[derive(Component)]
pub struct EffectBatch {
    kind: Kind,
}

pub fn spawn_effect_batches(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    atlas: &EffectAtlas,
) -> [Entity; 3] {
    [Kind::Solid, Kind::Own, Kind::Faint].map(|kind| {
        let sheet = atlas.sheet(kind);
        crate::sprites::spawn_batch(
            commands,
            meshes,
            sheet.material.clone(),
            EffectBatch { kind },
        )
    })
}

/// The quads of one batch, as they are built.
#[derive(Default)]
struct Quads {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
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
    mut first_seen: ResMut<FirstSeen>,
    camera: Query<&Transform, With<Camera3d>>,
    batches: Query<(&Mesh3d, &EffectBatch)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Some(atlas), Ok(camera)) = (atlas, camera.single()) else {
        return;
    };
    let mut solid = Quads::default();
    let mut own = Quads::default();
    let mut faint = Quads::default();
    let now = time.elapsed_secs();
    first_seen
        .0
        .retain(|&id, _| world.0.thing(id).is_some_and(|thing| !thing.dormant));

    for thing in world.0.things().filter(|thing| !thing.dormant) {
        let Some(look) = look_of(thing, markers.0) else {
            continue;
        };
        let sheet = atlas.sheet(look.kind());
        let quads = match look.kind() {
            Kind::Solid => &mut solid,
            Kind::Own => &mut own,
            Kind::Faint => &mut faint,
        };
        let frame = if let Some(once) = look.own {
            let since = now - *first_seen.0.entry(thing.id).or_insert(now);
            let frame = (since * OWN_FRAMES_PER_SECOND) as usize;
            if once == Plays::Once && frame >= look.count {
                continue;
            }
            frame
        } else {
            (scatter(thing.id.0, 9) * look.count as f32) as usize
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
        let tint = shade_of(thing)
            .map_or(Color::WHITE, |shade| atlas.tints[shade])
            .to_linear()
            .to_f32_array();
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
            quads.colors.push(tint);
        }
        quads
            .indices
            .extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
    }

    for (handle, batch) in &batches {
        let quads = std::mem::take(match batch.kind {
            Kind::Solid => &mut solid,
            Kind::Own => &mut own,
            Kind::Faint => &mut faint,
        });
        if let Some(mut mesh) = meshes.get_mut(&handle.0) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, quads.positions);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, quads.normals);
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, quads.uvs);
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, quads.colors);
            mesh.insert_indices(Indices::U32(quads.indices));
        }
    }
}
