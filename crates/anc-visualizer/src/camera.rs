use crate::scene::SceneState;
use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::prelude::*;

/// Interactive orbit / pan / zoom camera controller.
#[derive(Component, Debug)]
pub struct OrbitCamera {
    pub focus: Vec3,
    pub radius: f32,
    pub yaw: f32,
    pub pitch: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            focus: Vec3::new(0.22, 0.0, 0.04),
            radius: 1.15,
            yaw: 0.65,
            pitch: 0.45,
        }
    }
}

impl OrbitCamera {
    pub fn compute_transform(&self) -> Transform {
        let rot = Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0);
        let offset = rot * Vec3::new(0.0, 0.0, self.radius);
        Transform::from_translation(self.focus + offset).looking_at(self.focus, Vec3::Y)
    }
}

pub fn spawn_camera(mut commands: Commands) {
    let orbit = OrbitCamera::default();
    let transform = orbit.compute_transform();
    commands.spawn((Camera3d::default(), transform, orbit));
}

pub fn orbit_camera_system(
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut mouse_motion: EventReader<MouseMotion>,
    mut mouse_wheel: EventReader<MouseWheel>,
    scene_state: Res<SceneState>,
    mut query: Query<(&mut OrbitCamera, &mut Transform)>,
) {
    let mut delta = Vec2::ZERO;
    for ev in mouse_motion.read() {
        delta += ev.delta;
    }

    let mut scroll = 0.0f32;
    for ev in mouse_wheel.read() {
        scroll += ev.y;
    }

    if scene_state.pointer_over_ui {
        return;
    }

    let Ok((mut orbit, mut transform)) = query.get_single_mut() else {
        return;
    };

    let shift_held = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let panning = mouse_buttons.pressed(MouseButton::Middle)
        || (mouse_buttons.pressed(MouseButton::Right) && shift_held);
    let orbiting = (mouse_buttons.pressed(MouseButton::Right) && !shift_held)
        || (mouse_buttons.pressed(MouseButton::Left) && !scene_state.is_dragging);

    if orbiting && delta != Vec2::ZERO {
        orbit.yaw -= delta.x * 0.006;
        orbit.pitch = (orbit.pitch + delta.y * 0.006).clamp(-1.45, 1.45);
    }

    if panning && delta != Vec2::ZERO {
        let right = transform.right();
        let up = transform.up();
        let pan_speed = orbit.radius * 0.0015;
        orbit.focus -= *right * (delta.x * pan_speed);
        orbit.focus += *up * (delta.y * pan_speed);
    }

    if scroll.abs() > 0.0 {
        orbit.radius = (orbit.radius * (1.0 - scroll * 0.08)).clamp(0.2, 5.0);
    }

    *transform = orbit.compute_transform();
}
