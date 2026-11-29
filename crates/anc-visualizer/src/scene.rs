use crate::{point3_to_vec3, vec3_to_point3};
use anc_core::SceneGeometry;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// Interactive draggable acoustic objects in the 3D scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DraggableKind {
    NoiseSource,
    ReferenceMic,
    Speaker,
    ErrorMic,
}

impl DraggableKind {
    pub fn index(self) -> usize {
        match self {
            DraggableKind::NoiseSource => 0,
            DraggableKind::ReferenceMic => 1,
            DraggableKind::Speaker => 2,
            DraggableKind::ErrorMic => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DraggableKind::NoiseSource => "Noise Source",
            DraggableKind::ReferenceMic => "Reference Mic",
            DraggableKind::Speaker => "Speaker",
            DraggableKind::ErrorMic => "Error Mic",
        }
    }

    pub fn pick_radius(self) -> f32 {
        match self {
            DraggableKind::NoiseSource => 0.045,
            DraggableKind::ReferenceMic => 0.028,
            DraggableKind::Speaker => 0.030,
            DraggableKind::ErrorMic => 0.028,
        }
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub struct DraggableObject {
    pub kind: DraggableKind,
}

/// Shared state between the 3D scene and the egui UI.
#[derive(Resource, Debug, Clone)]
pub struct SceneState {
    pub geometry: SceneGeometry,
    pub visible: [bool; 4],
    pub selected: Option<DraggableKind>,
    pub is_dragging: bool,
    pub drag_plane_y: f32,
    pub pointer_over_ui: bool,
}

impl SceneState {
    pub fn new(geometry: SceneGeometry) -> Self {
        Self {
            geometry,
            visible: [true; 4],
            selected: Some(DraggableKind::NoiseSource),
            is_dragging: false,
            drag_plane_y: 0.0,
            pointer_over_ui: false,
        }
    }

    pub fn is_visible(&self, kind: DraggableKind) -> bool {
        self.visible[kind.index()]
    }

    pub fn toggle_visible(&mut self, kind: DraggableKind) {
        let idx = kind.index();
        self.visible[idx] = !self.visible[idx];
    }

    pub fn get_pos(&self, kind: DraggableKind) -> Vec3 {
        match kind {
            DraggableKind::NoiseSource => point3_to_vec3(self.geometry.noise_source),
            DraggableKind::ReferenceMic => point3_to_vec3(self.geometry.ref_mic),
            DraggableKind::Speaker => point3_to_vec3(self.geometry.speaker),
            DraggableKind::ErrorMic => point3_to_vec3(self.geometry.error_mic),
        }
    }

    pub fn set_pos(&mut self, kind: DraggableKind, pos: Vec3) {
        let p = vec3_to_point3(pos);
        match kind {
            DraggableKind::NoiseSource => self.geometry.noise_source = p,
            DraggableKind::ReferenceMic => self.geometry.ref_mic = p,
            DraggableKind::Speaker => self.geometry.speaker = p,
            DraggableKind::ErrorMic => self.geometry.error_mic = p,
        }
    }
}

pub fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    scene_state: Res<SceneState>,
) {
    // Ambient & directional lighting
    commands.insert_resource(AmbientLight {
        color: Color::WHITE,
        brightness: 450.0,
    });
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(1.2, 2.0, 1.5).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // 1. Simplified Head (ellipsoid at origin, ~19 cm diameter)
    let head_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.72, 0.64),
        perceptual_roughness: 0.75,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Sphere::new(0.092))),
        MeshMaterial3d(head_mat.clone()),
        Transform::from_xyz(0.0, 0.0, 0.0).with_scale(Vec3::new(0.95, 1.15, 1.05)),
    ));

    // Nose indicator so head orientation (+Z forward, +X right ear) is immediately clear
    commands.spawn((
        Mesh3d(meshes.add(Cone::new(0.014, 0.032))),
        MeshMaterial3d(head_mat.clone()),
        Transform::from_xyz(0.0, -0.005, 0.105)
            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
    ));

    // 2. Simplified Right Ear (outer pinna torus + ear canal base)
    let ear_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.78, 0.64, 0.56),
        perceptual_roughness: 0.7,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Torus::new(0.007, 0.026))),
        MeshMaterial3d(ear_mat),
        Transform::from_xyz(0.095, 0.0, 0.0)
            .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))
            .with_scale(Vec3::new(1.25, 0.6, 0.85)),
    ));

    // 3. Simplified Ear-clip Headphone arch (decorative housing around the ear)
    let clip_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.22, 0.24, 0.28),
        metallic: 0.3,
        perceptual_roughness: 0.4,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Torus::new(0.005, 0.022))),
        MeshMaterial3d(clip_mat),
        Transform::from_xyz(0.118, 0.004, 0.006)
            .with_rotation(Quat::from_rotation_y(0.25))
            .with_scale(Vec3::new(1.1, 0.85, 0.9)),
    ));

    // 4. Draggable Acoustic Objects with distinct colors
    let noise_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.22, 0.18),
        emissive: LinearRgba::rgb(0.45, 0.05, 0.02),
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Sphere::new(0.026))),
        MeshMaterial3d(noise_mat),
        Transform::from_translation(scene_state.get_pos(DraggableKind::NoiseSource)),
        DraggableObject {
            kind: DraggableKind::NoiseSource,
        },
    ));

    let ref_mic_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.12, 0.72, 0.98),
        emissive: LinearRgba::rgb(0.02, 0.2, 0.35),
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Sphere::new(0.011))),
        MeshMaterial3d(ref_mic_mat),
        Transform::from_translation(scene_state.get_pos(DraggableKind::ReferenceMic)),
        DraggableObject {
            kind: DraggableKind::ReferenceMic,
        },
    ));

    let speaker_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.98, 0.75, 0.12),
        emissive: LinearRgba::rgb(0.35, 0.22, 0.02),
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Sphere::new(0.013))),
        MeshMaterial3d(speaker_mat),
        Transform::from_translation(scene_state.get_pos(DraggableKind::Speaker)),
        DraggableObject {
            kind: DraggableKind::Speaker,
        },
    ));

    let error_mic_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.92, 0.40),
        emissive: LinearRgba::rgb(0.04, 0.3, 0.08),
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Sphere::new(0.010))),
        MeshMaterial3d(error_mic_mat),
        Transform::from_translation(scene_state.get_pos(DraggableKind::ErrorMic)),
        DraggableObject {
            kind: DraggableKind::ErrorMic,
        },
    ));
}

/// Ray-sphere picking and horizontal-plane dragging for acoustic objects.
pub fn handle_object_dragging(
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform)>,
    mut scene_state: ResMut<SceneState>,
) {
    if scene_state.pointer_over_ui {
        if mouse_buttons.just_released(MouseButton::Left) {
            scene_state.is_dragging = false;
        }
        return;
    }

    let Ok(window) = window_q.get_single() else {
        return;
    };
    let Some(cursor_pos) = window.cursor_position() else {
        return;
    };
    let Ok((camera, cam_transform)) = camera_q.get_single() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(cam_transform, cursor_pos) else {
        return;
    };

    if mouse_buttons.just_pressed(MouseButton::Left) {
        let candidates = [
            DraggableKind::NoiseSource,
            DraggableKind::ReferenceMic,
            DraggableKind::Speaker,
            DraggableKind::ErrorMic,
        ];
        let mut best: Option<(DraggableKind, f32)> = None;
        for kind in candidates {
            let center = scene_state.get_pos(kind);
            if let Some(t) =
                ray_sphere_intersect(ray.origin, *ray.direction, center, kind.pick_radius())
            {
                if best.is_none_or(|(_, bt)| t < bt) {
                    best = Some((kind, t));
                }
            }
        }
        if let Some((kind, _)) = best {
            scene_state.selected = Some(kind);
            scene_state.is_dragging = true;
            scene_state.drag_plane_y = scene_state.get_pos(kind).y;
        }
    }

    if mouse_buttons.pressed(MouseButton::Left) && scene_state.is_dragging {
        if let Some(kind) = scene_state.selected {
            let dir = *ray.direction;
            if dir.y.abs() > 1e-4 {
                let t = (scene_state.drag_plane_y - ray.origin.y) / dir.y;
                if t > 0.0 && t < 10.0 {
                    let hit = ray.origin + dir * t;
                    let clamped = Vec3::new(
                        hit.x.clamp(-1.5, 1.5),
                        scene_state.drag_plane_y,
                        hit.z.clamp(-1.5, 1.5),
                    );
                    scene_state.set_pos(kind, clamped);
                }
            }
        }
    }

    if mouse_buttons.just_released(MouseButton::Left) {
        scene_state.is_dragging = false;
    }
}

fn ray_sphere_intersect(origin: Vec3, dir: Vec3, center: Vec3, radius: f32) -> Option<f32> {
    let oc = origin - center;
    let b = oc.dot(dir);
    let c = oc.dot(oc) - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    if t > 0.0 {
        Some(t)
    } else {
        None
    }
}

/// Keep Bevy entity transforms and visibility synchronized with `SceneState`.
pub fn sync_scene_transforms(
    scene_state: Res<SceneState>,
    mut query: Query<(&DraggableObject, &mut Transform, &mut Visibility)>,
) {
    for (obj, mut transform, mut vis) in &mut query {
        transform.translation = scene_state.get_pos(obj.kind);
        *vis = if scene_state.is_visible(obj.kind) {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

/// Draw acoustic propagation paths, coordinate axes, and selection ring using Gizmos.
pub fn draw_scene_gizmos(mut gizmos: Gizmos, scene_state: Res<SceneState>) {
    let noise = scene_state.get_pos(DraggableKind::NoiseSource);
    let ref_mic = scene_state.get_pos(DraggableKind::ReferenceMic);
    let speaker = scene_state.get_pos(DraggableKind::Speaker);
    let error_mic = scene_state.get_pos(DraggableKind::ErrorMic);

    // Acoustic propagation path lines
    gizmos.line(noise, ref_mic, Color::srgba(0.2, 0.8, 1.0, 0.75));
    gizmos.line(noise, error_mic, Color::srgba(1.0, 0.35, 0.25, 0.65));
    gizmos.line(speaker, error_mic, Color::srgba(1.0, 0.85, 0.2, 0.9));

    // Selection highlight ring
    if let Some(sel) = scene_state.selected {
        let pos = scene_state.get_pos(sel);
        let r = sel.pick_radius() * 0.95;
        gizmos.circle(
            Isometry3d::new(pos, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            r,
            Color::WHITE,
        );
    }

    // Small world origin axes (X=red, Y=green, Z=blue, length 0.12 m)
    let origin = Vec3::new(0.0, -0.14, 0.0);
    gizmos.line(origin, origin + Vec3::X * 0.12, Color::srgb(0.9, 0.2, 0.2));
    gizmos.line(origin, origin + Vec3::Y * 0.12, Color::srgb(0.2, 0.9, 0.2));
    gizmos.line(origin, origin + Vec3::Z * 0.12, Color::srgb(0.2, 0.4, 0.9));
}
