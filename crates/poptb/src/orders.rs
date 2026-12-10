//! Picking people and sending them places with the mouse.
//!
//! As in the original: a click on one of your people picks it (with shift,
//! as well as those already picked), a click on the ground sends the
//! picked ones there, and a right click lets them go. Dragging a box picks
//! everyone of yours whose feet are in it (with shift, as well).

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use pop_render::globe::cells_of;
use pop_render::land_field::RenderLand;
use pop_render::{GameWorld, ViewFocus};
use pop_sim::Command;
use pop_world::{CELL_UNITS, PersonKind, Thing, ThingClass, Tribe, WORLD_UNITS, WorldPos};

use crate::game::Orders;
use crate::laying::Laying;
use crate::overlay::OverOverlay;

/// The tribe at the mouse, once it is chosen.
static PLAYER: std::sync::OnceLock<Tribe> = std::sync::OnceLock::new();

/// The tribe at the mouse: the first, unless another was chosen.
pub fn player() -> Tribe {
    PLAYER.get().copied().unwrap_or(Tribe::Blue)
}

/// Chooses the tribe at the mouse, before the game begins: once only.
pub fn choose_player(tribe: Tribe) {
    let _ = PLAYER.set(tribe);
}

/// How near the pointer has to be to a person to mean it, in pixels.
const REACH: f32 = 16.0;
/// How tall a person is taken to be when pointed at, in cells.
const HEIGHT: f32 = 0.22;
/// A right click that moved further than this was turning the camera; a
/// left one, dragging a box.
const STILL: f32 = 4.0;

/// Where the left button went down, while it is held.
#[derive(Resource, Default)]
pub(crate) struct Pressed(Option<Vec2>);

/// The box being dragged, drawn over the view.
#[derive(Component)]
struct DragBox;

/// Clicks to make on set frames, for trying things out unattended: where
/// the left button goes down and where it comes up (a drag if apart).
#[derive(Resource, Default)]
pub struct ScriptedClicks(pub Vec<(u32, Vec2, Vec2)>);

/// Where the left button was clicked this frame, if it was: by the mouse,
/// or by a scripted click (where it comes up), on the frames counted as
/// [`point_and_click`] counts them.
pub(crate) fn left_click(
    window: &Window,
    mouse: &ButtonInput<MouseButton>,
    scripted: &ScriptedClicks,
    frame: &bevy::diagnostic::FrameCount,
) -> Option<Vec2> {
    let now = frame.0 + 1;
    match scripted.0.iter().find(|(at, ..)| *at == now) {
        Some(&(_, _, to)) => Some(to),
        None if mouse.just_pressed(MouseButton::Left) => window.cursor_position(),
        None => None,
    }
}

pub struct OrdersPlugin;

impl Plugin for OrdersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScriptedClicks>()
            .init_resource::<Pressed>()
            // Kept even when nothing is heard, as on unattended runs.
            .init_resource::<crate::sounds::Interface>()
            .add_systems(Startup, spawn_box)
            .add_systems(
                Update,
                (
                    point_and_click,
                    mark_selected,
                    draw_box,
                    let_out,
                    groups,
                    drain,
                    shape_land,
                    call_to_arms,
                    picked_page,
                )
                    .run_if(resource_exists::<RenderLand>)
                    .run_if(crate::flyby::free),
            );
    }
}

fn is_follower(thing: &Thing) -> bool {
    thing.tribe == Some(player())
        && !thing.dormant
        && matches!(thing.class, ThingClass::Person(kind) if pop_sim::people::takes_orders(kind))
}

/// Where a ray meets the land or the sea, as a map position in cells.
pub(crate) fn ground_under(ray: Ray3d, focus: &ViewFocus, land: &RenderLand) -> Option<Vec2> {
    const STEP: f32 = 0.25;
    let below = |along: f32| {
        let (cells, height) = focus.locate(ray.get_point(along));
        height <= land.height_at(cells).max(0.0)
    };
    let mut far = (1..2000)
        .map(|step| step as f32 * STEP)
        .find(|&along| below(along))?;
    let mut near = far - STEP;
    for _ in 0..12 {
        let middle = (near + far) / 2.0;
        if below(middle) {
            far = middle;
        } else {
            near = middle;
        }
    }
    Some(focus.locate(ray.get_point(far)).0)
}

pub(crate) fn world_pos(cells: Vec2) -> WorldPos {
    let units =
        |cells: f32| ((cells * CELL_UNITS as f32) as i64).rem_euclid(WORLD_UNITS as i64) as u16;
    WorldPos::new(units(cells.x), units(cells.y))
}

#[allow(clippy::too_many_arguments)]
/// Where the player's orders go, and the click heard as one is given.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Giving<'w> {
    orders: ResMut<'w, Orders>,
    interface: ResMut<'w, crate::sounds::Interface>,
}

pub(crate) fn point_and_click(
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    scripted: Res<ScriptedClicks>,
    laying: Res<Laying>,
    casting: Res<crate::spells::Casting>,
    over_overlay: Res<OverOverlay>,
    mut giving: Giving,
    mut pressed: ResMut<Pressed>,
    mut turned: Local<f32>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    if buttons.just_pressed(MouseButton::Right) {
        *turned = 0.0;
    }
    if buttons.pressed(MouseButton::Right) {
        *turned += motion.delta.length();
    }
    if buttons.just_released(MouseButton::Right) && *turned < STILL {
        giving.orders.0.push(Command::Deselect { tribe: player() });
    }
    // A click while a building is laid out or a spell picked is for
    // that, and one on the map or a panel for that.
    if buttons.just_pressed(MouseButton::Left)
        && laying.0.is_none()
        && casting.0.is_none()
        && !over_overlay.0
    {
        pressed.0 = window.cursor_position();
    }
    let scripted = scripted.0.iter().find(|(at, ..)| *at == *frame);
    let released = match scripted {
        Some(&(_, from, to)) => Some((from, to)),
        None if buttons.just_released(MouseButton::Left) => {
            pressed.0.take().zip(window.cursor_position())
        }
        None => None,
    };
    let (camera, camera_transform) = *camera;
    let add = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if let Some((from, to)) = released
        && from.distance(to) >= STILL
    {
        let (low, high) = (from.min(to), from.max(to));
        let mut first = true;
        let mut picked = Vec::new();
        for thing in world.0.things().filter(|thing| is_follower(thing)) {
            let cells = cells_of(thing.pos);
            let (foot, _) = focus.place(cells, land.height_at(cells).max(0.0));
            let Ok(foot) = camera.world_to_viewport(camera_transform, foot) else {
                continue;
            };
            if foot.cmpge(low).all() && foot.cmple(high).all() {
                giving.orders.0.push(Command::Select {
                    tribe: player(),
                    thing: thing.id,
                    add: add || !first,
                });
                first = false;
                picked.push(thing);
            }
        }
        answer(&world.0, &picked, add, &mut giving.interface);
        return;
    }
    let Some((_, pointer)) = released else {
        return;
    };

    // The person whose figure the pointer is nearest to, if near enough.
    let pointed_at = world
        .0
        .things()
        .filter(|thing| is_follower(thing))
        .filter_map(|thing| {
            let cells = cells_of(thing.pos);
            let (foot, upright) = focus.place(cells, land.height_at(cells).max(0.0));
            let head = foot + upright * Vec3::Y * HEIGHT;
            let foot = camera.world_to_viewport(camera_transform, foot).ok()?;
            let head = camera.world_to_viewport(camera_transform, head).ok()?;
            let along = ((pointer - foot).dot(head - foot)
                / (head - foot).length_squared().max(1e-6))
            .clamp(0.0, 1.0);
            let apart = pointer.distance(foot + (head - foot) * along);
            (apart < REACH).then_some((apart, thing.id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));

    if let Some((_, thing)) = pointed_at {
        giving.orders.0.push(Command::Select {
            tribe: player(),
            thing,
            add,
        });
        if let Some(thing) = world.0.things().find(|it| it.id == thing) {
            answer(&world.0, &[thing], add, &mut giving.interface);
        }
    } else if world
        .0
        .things()
        .any(|thing| thing.selected && is_follower(thing))
        && let Ok(ray) = camera.viewport_to_world(camera_transform, pointer)
        && let Some(cells) = ground_under(ray, &focus, &land)
    {
        // With shift held the walk is added to what they were told
        // before, as the original's packet `0x58` does.
        let to = world_pos(cells);
        giving.orders.0.push(if add {
            Command::Queue {
                place: 1,
                command: Box::new(Command::Walk {
                    tribe: player(),
                    to,
                    keep_picked: true,
                }),
            }
        } else {
            Command::Walk {
                tribe: player(),
                to,
                keep_picked: true,
            }
        });
        giving.interface.0.push((crate::sounds::ORDERED, None));
    }
}

/// U lets one of those aboard the player's vehicle under the pointer out
/// by it and picks the rest, as the panel's button does (action `0x75` of
/// `0x4aab80`: packets `0x60` for the first aboard and `0x67`, and the
/// click). Y lets the first inside the player's building under the
/// pointer out (action `0x74`: packet `0x2b`, and the click). I picks
/// those in the player's building or vehicle under the pointer (action
/// `0x76`: packet `0x67`, and the click). O picks the player's person
/// under the pointer, or lets go of it (action `0x7d`: packet `0x2a`, and
/// the click). K sets the player's building under the pointer to be
/// dismantled, or keeps it (packet `0x40`; the original does this from
/// the building's panel). J has the picked spies disguise themselves as
/// the tribe of the person or building under the pointer (order kind
/// 16).
fn let_out(
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    keys: Res<ButtonInput<KeyCode>>,
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    mut giving: Giving,
) {
    let vehicles = keys.just_pressed(KeyCode::KeyU);
    let buildings = keys.just_pressed(KeyCode::KeyY);
    let picks = keys.just_pressed(KeyCode::KeyI);
    let toggles = keys.just_pressed(KeyCode::KeyO);
    let dismantles = keys.just_pressed(KeyCode::KeyK);
    let disguises = keys.just_pressed(KeyCode::KeyJ);
    if !vehicles && !buildings && !picks && !toggles && !dismantles && !disguises {
        return;
    }
    let Some(pointer) = window.cursor_position() else {
        return;
    };
    let (camera, camera_transform) = *camera;
    let under = world
        .0
        .things()
        .filter(|thing| {
            if disguises {
                return thing.tribe.is_some()
                    && matches!(
                        thing.class,
                        ThingClass::Building(_) | ThingClass::Person(_)
                    );
            }
            thing.tribe == Some(player())
                && match thing.class {
                    ThingClass::Vehicle(_) => vehicles || picks,
                    ThingClass::Building(_) => buildings || picks || dismantles,
                    ThingClass::Person(_) => toggles,
                    _ => false,
                }
        })
        .filter_map(|thing| {
            let cells = cells_of(thing.pos);
            let (foot, _) = focus.place(cells, land.height_at(cells).max(0.0));
            let foot = camera.world_to_viewport(camera_transform, foot).ok()?;
            let apart = pointer.distance(foot);
            (apart < THING_REACH).then_some((apart, thing.id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, thing)) = under else {
        return;
    };
    if disguises {
        let looks = world
            .0
            .things()
            .find(|other| other.id == thing)
            .and_then(|other| other.tribe);
        if let Some(looks) = looks {
            giving.orders.0.push(Command::Disguise {
                tribe: player(),
                looks,
                keep_picked: true,
            });
        }
        return;
    }
    if vehicles {
        giving.orders.0.push(Command::Unload {
            tribe: player(),
            vehicle: thing,
            all: false,
        });
    } else if buildings {
        giving.orders.0.push(Command::LetOut {
            tribe: player(),
            building: thing,
        });
    }
    if dismantles {
        // Pressed again on one being dismantled, it is kept.
        let on = world
            .0
            .things()
            .find(|other| other.id == thing)
            .and_then(|other| other.building)
            .is_some_and(|building| !building.dismantling);
        giving.orders.0.push(Command::Dismantle {
            tribe: player(),
            building: thing,
            on,
        });
    }
    if toggles {
        giving.orders.0.push(Command::Toggle {
            tribe: player(),
            thing,
            alone: false,
        });
    }
    if vehicles || picks {
        giving.orders.0.push(Command::PickIn {
            tribe: player(),
            thing,
            pick: true,
        });
    }
    giving.interface.0.push((crate::sounds::ORDERED, None));
}

/// G dries up the player's swamp under the pointer, as the panel's
/// action `0xb3` does: only with one of theirs within three there
/// (`0x49a220`), packet `0x78`, and the click. (The sparks it makes there,
/// effect `0x3d` by `0x4edbd0`, are not shown.)
fn drain(
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    keys: Res<ButtonInput<KeyCode>>,
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    mut giving: Giving,
) {
    if !keys.just_pressed(KeyCode::KeyG) {
        return;
    }
    let (camera, camera_transform) = *camera;
    let Some(cells) = window
        .cursor_position()
        .and_then(|pointer| camera.viewport_to_world(camera_transform, pointer).ok())
        .and_then(|ray| ground_under(ray, &focus, &land))
    else {
        return;
    };
    let to = world_pos(cells);
    let at = ((to.x >> 8) as u8, (to.z >> 8) as u8);
    let near = |a: u8, b: u8| {
        let apart = a.abs_diff(b);
        apart.min(0u8.wrapping_sub(apart)) <= 3
    };
    let any = world.0.things().any(|thing| {
        thing.tribe == Some(player())
            && matches!(thing.effect, Some(pop_world::Effect::Swamp { .. }))
            && near((thing.pos.x >> 8) as u8, at.0)
            && near((thing.pos.z >> 8) as u8, at.1)
    });
    if any {
        giving.orders.0.push(Command::Drain {
            tribe: player(),
            at,
        });
        giving.interface.0.push((crate::sounds::ORDERED, None));
    }
}

/// `]` raises and `[` lowers the land round the grid point nearest the
/// pointer, as the panel's actions `0xc3` and `0xc2` do (packet `0x85`,
/// and the click). (The original offers them only in a mode, flag `0x20`
/// of `0x89d17c`, near the tribe's `0x89dad9`; here always.)
fn shape_land(
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    keys: Res<ButtonInput<KeyCode>>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    mut giving: Giving,
) {
    let raise = keys.just_pressed(KeyCode::BracketRight);
    if !raise && !keys.just_pressed(KeyCode::BracketLeft) {
        return;
    }
    let (camera, camera_transform) = *camera;
    let Some(cells) = window
        .cursor_position()
        .and_then(|pointer| camera.viewport_to_world(camera_transform, pointer).ok())
        .and_then(|ray| ground_under(ray, &focus, &land))
    else {
        return;
    };
    let to = world_pos(cells);
    // The nearest grid point (`(byte + 1) & 0xfe`).
    let point = |units: u16| ((units >> 8) as u8).wrapping_add(1) & 0xfe;
    giving.orders.0.push(Command::ShapeLand {
        tribe: player(),
        raise,
        at: (point(to.x), point(to.z)),
    });
    giving.interface.0.push((crate::sounds::ORDERED, None));
}

/// V has the player's guard towers call their people to arms, as the
/// panel's action `0xbf` does (packet `0x7c`).
fn call_to_arms(keys: Res<ButtonInput<KeyCode>>, mut giving: Giving) {
    if keys.just_pressed(KeyCode::KeyV) {
        giving
            .orders
            .0
            .push(Command::CallToArms { tribe: player() });
    }
}

/// Ctrl and a digit 1 to 5 stores the picked as that group (packet
/// `0x46`); the digit alone picks the group, shift adding it to those
/// picked (packet `0x47`, as the panel's actions `0x8a` to `0x8e` queue
/// by `0x47c350`).
fn groups(keys: Res<ButtonInput<KeyCode>>, mut giving: Giving) {
    const DIGITS: [KeyCode; 5] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
    ];
    let Some(group) = DIGITS.iter().position(|key| keys.just_pressed(*key)) else {
        return;
    };
    let group = group as u8 + 1;
    let held = |a, b| keys.pressed(a) || keys.pressed(b);
    // With Alt the digits keep views (`crate::views`).
    if held(KeyCode::AltLeft, KeyCode::AltRight) {
        return;
    }
    giving
        .orders
        .0
        .push(if held(KeyCode::ControlLeft, KeyCode::ControlRight) {
            Command::StoreGroup {
                tribe: player(),
                group,
            }
        } else {
            Command::RecallGroup {
                tribe: player(),
                group,
                add: held(KeyCode::ShiftLeft, KeyCode::ShiftRight),
            }
        });
    giving.interface.0.push((crate::sounds::ORDERED, None));
}

/// How near the pointer has to be to a vehicle or building to mean it,
/// in pixels.
const THING_REACH: f32 = 40.0;

/// The people just picked answer, heard where the last of them stands
/// (`0x489c40`, called as people are picked, `0x43e8e0` and
/// `0x4449d0`): of all those picked then, the spies, the preachers, the
/// shaman and the rest each answer as one, two, three or more (the
/// original counts those of its list at `0x881` with bit `0x80` of
/// `0x7a`).
fn answer(
    world: &pop_world::World,
    just: &[&Thing],
    add: bool,
    sounds: &mut crate::sounds::Interface,
) {
    let Some(last) = just.last() else {
        return;
    };
    let before = world
        .things()
        .filter(|thing| add && thing.selected && is_follower(thing))
        .filter(|thing| !just.iter().any(|it| it.id == thing.id));
    let (mut spies, mut preachers, mut shamans, mut rest) = (0, 0, 0, 0);
    for thing in before.chain(just.iter().copied()) {
        match thing.class {
            ThingClass::Person(PersonKind::Spy) => spies += 1,
            ThingClass::Person(PersonKind::Preacher) => preachers += 1,
            ThingClass::Person(PersonKind::Shaman) => shamans += 1,
            _ => rest += 1,
        }
    }
    let by_count = |count: usize, voices: [u16; 4]| (count > 0).then(|| voices[count.min(4) - 1]);
    let voices = [
        by_count(spies, SPIES_ANSWER),
        by_count(preachers, PREACHERS_ANSWER),
        (shamans > 0).then_some(SHAMAN_ANSWERS),
        by_count(rest, OTHERS_ANSWER),
    ];
    for voice in voices.into_iter().flatten() {
        sounds.0.push((voice, Some(last.pos)));
    }
}

/// The voices of one, two, three and more spies picked, of preachers
/// and of the others, and the shaman's.
const SPIES_ANSWER: [u16; 4] = [0x56, 0x46, 0x47, 0x48];
const PREACHERS_ANSWER: [u16; 4] = [0x57, 0x49, 0x4a, 0x4b];
const OTHERS_ANSWER: [u16; 4] = [0x58, 0x43, 0x44, 0x45];
const SHAMAN_ANSWERS: u16 = 0x18;

/// Rings the feet of the people who are picked.
/// The sound of the panel turning to the page of those picked
/// (`0x47a550` going to page `0xc`, as the packets that pick ask it to).
const PICKED_PAGE: u16 = 0x62;

/// The panel turns to the page of those picked as the player comes to
/// have someone picked, and is heard doing so. (The original turns back to
/// it from its other pages too, when a pick is made; those pages are not
/// built.)
fn picked_page(world: Res<GameWorld>, mut was: Local<bool>, mut giving: Giving) {
    let picked = world
        .0
        .things()
        .any(|thing| thing.selected && thing.tribe == Some(player()) && is_follower(thing));
    if picked && !*was {
        giving.interface.0.push((PICKED_PAGE, None));
    }
    *was = picked;
}

fn mark_selected(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    mut gizmos: Gizmos,
) {
    for thing in world.0.things().filter(|thing| thing.selected) {
        let cells = cells_of(thing.pos);
        let (foot, upright) = focus.place(cells, land.height_at(cells).max(0.0) + 0.02);
        let flat = upright * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        gizmos.circle(
            Isometry3d::new(foot, flat),
            0.12,
            Color::srgb(1.0, 0.95, 0.4),
        );
    }
}

fn spawn_box(mut commands: Commands) {
    commands.spawn((
        DragBox,
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgb(1.0, 0.95, 0.4)),
        BackgroundColor(Color::srgba(1.0, 0.95, 0.4, 0.08)),
        Visibility::Hidden,
    ));
}

/// Shows the box from where the left button went down to the pointer.
fn draw_box(
    window: Single<&Window>,
    pressed: Res<Pressed>,
    drag_box: Single<(&mut Node, &mut Visibility), With<DragBox>>,
) {
    let (mut node, mut visibility) = drag_box.into_inner();
    let corners = pressed.0.zip(window.cursor_position());
    let Some((from, to)) = corners.filter(|(from, to)| from.distance(*to) >= STILL) else {
        *visibility = Visibility::Hidden;
        return;
    };
    let (low, high) = (from.min(to), from.max(to));
    node.left = Val::Px(low.x);
    node.top = Val::Px(low.y);
    node.width = Val::Px(high.x - low.x);
    node.height = Val::Px(high.y - low.y);
    *visibility = Visibility::Visible;
}
