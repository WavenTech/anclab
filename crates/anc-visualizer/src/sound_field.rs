use crate::scene::SceneState;
use anc_core::SPEED_OF_SOUND;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::f64::consts::TAU;

const GRID_RES: usize = 96;
const PLANE_SIZE: f32 = 1.2;
const PLANE_CENTER_X: f32 = 0.25;
const PLANE_CENTER_Z: f32 = 0.05;

/// State controlling the 2D single-frequency free-field sound field slice plane.
///
/// Model: p(r) = A * exp(-j k r) / r, where k = 2 * pi * f / c.
/// Note: Single-frequency free-field approximation, NOT a full 3D time-domain wave simulation.
#[derive(Resource, Debug, Clone)]
pub struct SoundFieldState {
    pub enabled: bool,
    pub show_anc_on: bool,
    pub frequency_hz: f64,
    pub slice_y: f32,
    /// Complex phasor (re, im) of the noise source extracted from simulation.
    pub source_phasor: (f64, f64),
    /// Complex phasor (re, im) of the speaker output extracted from FxLMS controller.
    pub speaker_phasor: (f64, f64),
}

impl Default for SoundFieldState {
    fn default() -> Self {
        Self {
            enabled: true,
            show_anc_on: true,
            frequency_hz: 400.0,
            slice_y: -0.04,
            source_phasor: (1.0, 0.0),
            speaker_phasor: (0.0, 0.0),
        }
    }
}

#[derive(Component)]
pub struct SoundFieldPlane;

#[derive(Resource)]
pub struct SoundFieldTextureHandle(pub Handle<Image>);

pub fn setup_sound_field(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    sf_state: Res<SoundFieldState>,
) {
    let image = Image::new_fill(
        Extent3d {
            width: GRID_RES as u32,
            height: GRID_RES as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[20, 30, 60, 180],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    let tex_handle = images.add(image);
    commands.insert_resource(SoundFieldTextureHandle(tex_handle.clone()));

    let mat = materials.add(StandardMaterial {
        base_color_texture: Some(tex_handle),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    });

    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(PLANE_SIZE, PLANE_SIZE))),
        MeshMaterial3d(mat),
        Transform::from_xyz(PLANE_CENTER_X, sf_state.slice_y, PLANE_CENTER_Z),
        SoundFieldPlane,
    ));
}

pub fn update_sound_field_texture(
    sf_state: Res<SoundFieldState>,
    scene_state: Res<SceneState>,
    tex_handle: Res<SoundFieldTextureHandle>,
    mut images: ResMut<Assets<Image>>,
    mut plane_q: Query<(&mut Transform, &mut Visibility), With<SoundFieldPlane>>,
) {
    if let Ok((mut transform, mut vis)) = plane_q.get_single_mut() {
        transform.translation.y = sf_state.slice_y;
        *vis = if sf_state.enabled {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    if !sf_state.enabled {
        return;
    }

    let Some(image) = images.get_mut(&tex_handle.0) else {
        return;
    };

    let freq = sf_state.frequency_hz.clamp(20.0, 8000.0);
    let k = TAU * freq / SPEED_OF_SOUND;

    let src = scene_state.geometry.noise_source;
    let spk = scene_state.geometry.speaker;
    let err = scene_state.geometry.error_mic;

    let (src_re, src_im) = sf_state.source_phasor;
    let (spk_re, spk_im) = if sf_state.show_anc_on {
        sf_state.speaker_phasor
    } else {
        (0.0, 0.0)
    };

    // Fallback amplitude if simulation hasn't started yet so the field is still informative
    let (src_re, src_im) = if src_re * src_re + src_im * src_im < 1e-8 {
        (1.0, 0.0)
    } else {
        (src_re, src_im)
    };

    let half = PLANE_SIZE as f64 * 0.5;
    let y = sf_state.slice_y as f64;

    let mut mags = vec![0.0f64; GRID_RES * GRID_RES];
    let mut max_mag = 1e-6f64;

    for iz in 0..GRID_RES {
        let vz = (iz as f64 + 0.5) / (GRID_RES as f64);
        let z = PLANE_CENTER_Z as f64 - half + vz * (PLANE_SIZE as f64);
        for ix in 0..GRID_RES {
            let vx = (ix as f64 + 0.5) / (GRID_RES as f64);
            let x = PLANE_CENTER_X as f64 - half + vx * (PLANE_SIZE as f64);

            // Noise source contribution: A_src * exp(-j k r_src) / r_src
            let r_src = ((x - src.x).powi(2) + (y - src.y).powi(2) + (z - src.z).powi(2))
                .sqrt()
                .max(0.04);
            let phase_src = -k * r_src;
            let (cs, ss) = (phase_src.cos(), phase_src.sin());
            let mut p_re = (src_re * cs - src_im * ss) / r_src;
            let mut p_im = (src_re * ss + src_im * cs) / r_src;

            // Speaker contribution when ANC is ON: A_spk * exp(-j k r_spk) / r_spk
            if sf_state.show_anc_on {
                let r_spk = ((x - spk.x).powi(2) + (y - spk.y).powi(2) + (z - spk.z).powi(2))
                    .sqrt()
                    .max(0.03);
                let phase_spk = -k * r_spk;
                let (ck, sk) = (phase_spk.cos(), phase_spk.sin());
                p_re += (spk_re * ck - spk_im * sk) / r_spk;
                p_im += (spk_re * sk + spk_im * ck) / r_spk;
            }

            let mag = (p_re * p_re + p_im * p_im).sqrt();
            mags[iz * GRID_RES + ix] = mag;
            if mag > max_mag {
                max_mag = mag;
            }
        }
    }

    // Normalize with a soft log scale so both quiet zones (near error mic) and loud zones are clear
    let data = &mut image.data;
    for iz in 0..GRID_RES {
        let vz = (iz as f64 + 0.5) / (GRID_RES as f64);
        let z = PLANE_CENTER_Z as f64 - half + vz * (PLANE_SIZE as f64);
        for ix in 0..GRID_RES {
            let vx = (ix as f64 + 0.5) / (GRID_RES as f64);
            let x = PLANE_CENTER_X as f64 - half + vx * (PLANE_SIZE as f64);

            let idx = iz * GRID_RES + ix;
            let norm = (mags[idx] / max_mag).clamp(0.0, 1.0);
            // Log-like compression for visual dynamic range
            let t = ((1.0 + 12.0 * norm).ln() / (13.0_f64).ln()).clamp(0.0, 1.0);
            let mut rgba = colormap_turbo_like(t);

            // Highlight Error Mic projection on the slice plane with a crisp green/white crosshair ring
            let d_err = ((x - err.x).powi(2) + (z - err.z).powi(2)).sqrt();
            if d_err < 0.018 && d_err > 0.008 {
                rgba = [40, 255, 110, 240];
            }

            let off = idx * 4;
            data[off] = rgba[0];
            data[off + 1] = rgba[1];
            data[off + 2] = rgba[2];
            data[off + 3] = rgba[3];
        }
    }
}

/// Perceptually clear blue -> cyan -> yellow -> red colormap with translucent alpha.
fn colormap_turbo_like(t: f64) -> [u8; 4] {
    let t = t.clamp(0.0, 1.0);
    let (r, g, b) = if t < 0.33 {
        let u = t / 0.33;
        (0.08 + 0.05 * u, 0.12 + 0.58 * u, 0.38 + 0.52 * u)
    } else if t < 0.66 {
        let u = (t - 0.33) / 0.33;
        (0.13 + 0.82 * u, 0.70 + 0.22 * u, 0.90 - 0.72 * u)
    } else {
        let u = (t - 0.66) / 0.34;
        (0.95 + 0.05 * u, 0.92 - 0.74 * u, 0.18 - 0.10 * u)
    };
    [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, 185]
}
