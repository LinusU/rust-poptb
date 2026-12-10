//! Views the player keeps (`0x47c590`, the panel's actions `0x1e` to
//! `0x21`) and goes back to (`0x22` to `0x25`, by command `0x16` of
//! `0x43de90`): four of them, each where the camera looks and the way it
//! faces. Keeping one is heard (`0xdd`); going back to one is heard
//! where it looks (`0xde`). Here Ctrl+Alt+1 to 4 keeps one and Alt+1 to 4
//! goes back to it. (The original goes back by a command each player's
//! game carries out in its turn, and marks the kept views in the tribe:
//! here only the camera goes.)

use bevy::prelude::*;
use pop_render::ViewFocus;
use pop_world::WorldPos;

use crate::camera::OrbitCamera;
use crate::sounds::Interface;

const KEPT: u16 = 0xdd;
const BACK: u16 = 0xde;

const KEYS: [KeyCode; 4] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
];

pub struct ViewsPlugin;

impl Plugin for ViewsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Interface>()
            .add_systems(Update, keep_or_go_back);
    }
}

fn keep_or_go_back(
    keys: Res<ButtonInput<KeyCode>>,
    focus: Option<ResMut<ViewFocus>>,
    orbit: Option<ResMut<OrbitCamera>>,
    mut kept: Local<[Option<(Vec2, f32)>; 4]>,
    mut interface: ResMut<Interface>,
) {
    let (Some(mut focus), Some(mut orbit)) = (focus, orbit) else {
        return;
    };
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    if !alt {
        return;
    }
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    for (slot, key) in KEYS.iter().enumerate() {
        if !keys.just_pressed(*key) {
            continue;
        }
        if ctrl {
            kept[slot] = Some((focus.cells, orbit.yaw));
            interface.0.push((KEPT, None));
        } else if let Some((cells, yaw)) = kept[slot] {
            focus.cells = cells;
            orbit.yaw = yaw;
            let at = WorldPos::new((cells.x * 512.0) as u16, (cells.y * 512.0) as u16);
            interface.0.push((BACK, Some(at)));
        }
    }
}
