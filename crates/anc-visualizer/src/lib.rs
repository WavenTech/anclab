pub mod camera;
pub mod scene;
pub mod sound_field;

use anc_core::{Point3, SceneGeometry};
use bevy::prelude::*;

pub use camera::OrbitCamera;
pub use scene::{DraggableKind, DraggableObject, SceneState};
pub use sound_field::SoundFieldState;

/// Convert `anc_core::Point3` (f64 meters) to Bevy `Vec3` (f32 meters).
pub fn point3_to_vec3(p: Point3) -> Vec3 {
    Vec3::new(p.x as f32, p.y as f32, p.z as f32)
}

/// Convert Bevy `Vec3` (f32 meters) to `anc_core::Point3` (f64 meters).
pub fn vec3_to_point3(v: Vec3) -> Point3 {
    Point3::new(v.x as f64, v.y as f64, v.z as f64)
}

/// Bevy plugin registering the 3D ANC scene, orbit camera, object picking/dragging,
/// and 2D free-field sound field slice visualization.
pub struct AncVisualizerPlugin;

impl Plugin for AncVisualizerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(SceneState::new(SceneGeometry::default()))
            .insert_resource(SoundFieldState::default())
            .add_systems(
                Startup,
                (
                    camera::spawn_camera,
                    scene::setup_scene,
                    sound_field::setup_sound_field,
                ),
            )
            .add_systems(
                Update,
                (
                    scene::handle_object_dragging,
                    camera::orbit_camera_system.after(scene::handle_object_dragging),
                    scene::sync_scene_transforms,
                    scene::draw_scene_gizmos,
                    sound_field::update_sound_field_texture,
                ),
            );
    }
}
