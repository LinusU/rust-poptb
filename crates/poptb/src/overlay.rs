//! What is drawn over the view and takes the clicks made on it, so that
//! they do not reach the land behind.

use bevy::prelude::*;

/// A node over the view that takes clicks.
#[derive(Component)]
pub struct TakesClicks;

/// Whether the pointer is over a node that takes clicks.
#[derive(Resource, Default)]
pub struct OverOverlay(pub bool);

pub struct OverlayPlugin;

impl Plugin for OverlayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OverOverlay>()
            .add_systems(PreUpdate, find_pointer);
    }
}

/// Where the pointer is across a node, from 0 at its top left corner to
/// 1 at its bottom right, if it is over it.
pub fn across(pointer: Vec2, node: &ComputedNode, transform: &UiGlobalTransform) -> Option<Vec2> {
    let scale = node.inverse_scale_factor();
    let size = node.size() * scale;
    let corner = transform.translation * scale - size / 2.0;
    let across = (pointer - corner) / size;
    (across.cmpge(Vec2::ZERO).all() && across.cmplt(Vec2::ONE).all()).then_some(across)
}

fn find_pointer(
    window: Single<&Window>,
    nodes: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<TakesClicks>>,
    mut over: ResMut<OverOverlay>,
) {
    over.0 = window.cursor_position().is_some_and(|pointer| {
        nodes.iter().any(|(node, transform, visible)| {
            visible.get() && across(pointer, node, transform).is_some()
        })
    });
}
