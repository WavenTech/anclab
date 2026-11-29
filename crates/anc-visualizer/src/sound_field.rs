use crate::scene::SceneState;
use anc_core::{AcousticPath, NoiseType, SPEED_OF_SOUND};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::f64::consts::TAU;

const GRID_RES: usize = 64;
const PLANE_SIZE: f32 = 1.2;
const PLANE_CENTER_X: f32 = 0.25;
const PLANE_CENTER_Z: f32 = 0.05;
const BROADBAND_WINDOW: usize = 96;

/// State controlling the 2D sound field slice plane.
///
/// Shares the exact same simplified free-field propagation model (`AcousticPath::compute_attenuation`,
/// `AcousticPath::sample_propagated`, `SPEED_OF_SOUND`) as the FxLMS simulation:
/// - For `NoiseType::Sine`: uses the actual noise frequency and complex phasors extracted from
///   the real noise source and real FxLMS speaker output.
/// - For `NoiseType::WhiteNoise`: propagates the real time-domain noise and speaker output buffers
///   to each spatial grid point and computes windowed RMS sound pressure.
/// - Both ANC ON and ANC OFF views share the same noise input, measurement window, and colormap scale.
#[derive(Resource, Debug, Clone)]
pub struct SoundFieldState {
    pub enabled: bool,
    pub show_anc_on: bool,
    pub slice_y: f32,
    pub noise_type: NoiseType,
    pub sine_frequency_hz: f64,
    pub sample_rate: f64,
    /// Complex phasor (re, im) of the real noise source (used in Sine mode).
    pub source_phasor: (f64, f64),
    /// Complex phasor (re, im) of the real FxLMS speaker output (used in Sine mode).
    pub speaker_phasor: (f64, f64),
    /// Recent time-domain noise source samples s(n) (used in WhiteNoise mode).
    pub source_buffer: Vec<f64>,
    /// Recent time-domain FxLMS speaker output samples y(n) (used in WhiteNoise mode).
    pub speaker_buffer: Vec<f64>,
    /// Reference RMS of the noise source for a consistent colormap scale across ANC ON/OFF.
    pub source_rms: f64,
}

impl Default for SoundFieldState {
    fn default() -> Self {
        Self {
            enabled: true,
            show_anc_on: true,
            slice_y: -0.04,
            noise_type: NoiseType::Sine,
            sine_frequency_hz: 400.0,
            sample_rate: 16_000.0,
            source_phasor: (0.0, 0.0),
            speaker_phasor: (0.0, 0.0),
            source_buffer: Vec::new(),
            speaker_buffer: Vec::new(),
            source_rms: 0.0,
        }
    }
}

#[derive(Component)]
pub struct SoundFieldPlane;

#[derive(Resource)]
pub struct SoundFieldTextureHandle {
    pub image: Handle<Image>,
    pub material: Handle<StandardMaterial>,
}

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
        &[18, 24, 38, 175],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    let tex_handle = images.add(image);

    let mat = materials.add(StandardMaterial {
        base_color_texture: Some(tex_handle.clone()),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    });

    commands.insert_resource(SoundFieldTextureHandle {
        image: tex_handle,
        material: mat.clone(),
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
    mut materials: ResMut<Assets<StandardMaterial>>,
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

    let Some(image) = images.get_mut(&tex_handle.image) else {
        return;
    };
    if let Some(mat) = materials.get_mut(&tex_handle.material) {
        mat.base_color_texture = Some(tex_handle.image.clone());
    }

    let src = scene_state.geometry.noise_source;
    let spk = scene_state.geometry.speaker;
    let err = scene_state.geometry.error_mic;
    let half = PLANE_SIZE as f64 * 0.5;
    let y = sf_state.slice_y as f64;

    // Consistent colormap reference scale based solely on the noise source RMS,
    // so ANC ON and ANC OFF are always mapped to the exact same color range.
    let has_signal = sf_state.source_rms > 1e-6;
    let ref_rms = (sf_state.source_rms * 0.35).max(1e-4);

    let k = TAU * sf_state.sine_frequency_hz.clamp(20.0, 8000.0) / SPEED_OF_SOUND;
    let (src_re, src_im) = sf_state.source_phasor;
    let (spk_re, spk_im) = if sf_state.show_anc_on {
        sf_state.speaker_phasor
    } else {
        (0.0, 0.0)
    };

    let buf_len = sf_state
        .source_buffer
        .len()
        .min(sf_state.speaker_buffer.len());
    let win_len = BROADBAND_WINDOW.min(buf_len);
    let win_start = buf_len.saturating_sub(win_len);

    let data = &mut image.data;
    for iz in 0..GRID_RES {
        let vz = (iz as f64 + 0.5) / (GRID_RES as f64);
        let z = PLANE_CENTER_Z as f64 - half + vz * (PLANE_SIZE as f64);
        for ix in 0..GRID_RES {
            let vx = (ix as f64 + 0.5) / (GRID_RES as f64);
            let x = PLANE_CENTER_X as f64 - half + vx * (PLANE_SIZE as f64);

            let mut rgba = if !has_signal {
                [18, 24, 38, 165]
            } else {
                let r_src =
                    ((x - src.x).powi(2) + (y - src.y).powi(2) + (z - src.z).powi(2)).sqrt();
                let r_spk =
                    ((x - spk.x).powi(2) + (y - spk.y).powi(2) + (z - spk.z).powi(2)).sqrt();

                let pressure_rms = match sf_state.noise_type {
                    NoiseType::Sine => {
                        let a_src = AcousticPath::compute_attenuation(r_src);
                        let phase_src = -k * r_src;
                        let (cs, ss) = (phase_src.cos(), phase_src.sin());
                        let mut p_re = (src_re * cs - src_im * ss) * a_src;
                        let mut p_im = (src_re * ss + src_im * cs) * a_src;

                        if sf_state.show_anc_on {
                            let a_spk = AcousticPath::compute_attenuation(r_spk);
                            let phase_spk = -k * r_spk;
                            let (ck, sk) = (phase_spk.cos(), phase_spk.sin());
                            p_re += (spk_re * ck - spk_im * sk) * a_spk;
                            p_im += (spk_re * sk + spk_im * ck) * a_spk;
                        }
                        // Phasor magnitude / sqrt(2) = RMS for a sinusoid
                        (p_re * p_re + p_im * p_im).sqrt() * std::f64::consts::FRAC_1_SQRT_2
                    }
                    NoiseType::WhiteNoise => {
                        if win_len == 0 {
                            0.0
                        } else {
                            let mut sum_sq = 0.0;
                            for n in win_start..buf_len {
                                let mut p = AcousticPath::sample_propagated(
                                    &sf_state.source_buffer,
                                    n,
                                    r_src,
                                    sf_state.sample_rate,
                                );
                                if sf_state.show_anc_on {
                                    p += AcousticPath::sample_propagated(
                                        &sf_state.speaker_buffer,
                                        n,
                                        r_spk,
                                        sf_state.sample_rate,
                                    );
                                }
                                sum_sq += p * p;
                            }
                            (sum_sq / win_len as f64).sqrt()
                        }
                    }
                };

                let norm = (pressure_rms / ref_rms).clamp(0.0, 1.0);
                let t = ((1.0 + 12.0 * norm).ln() / (13.0_f64).ln()).clamp(0.0, 1.0);
                colormap_turbo_like(t)
            };

            // Highlight Error Mic projection on the slice plane with a crisp green ring
            let d_err = ((x - err.x).powi(2) + (z - err.z).powi(2)).sqrt();
            if d_err < 0.018 && d_err > 0.008 {
                rgba = [40, 255, 110, 240];
            }

            let off = (iz * GRID_RES + ix) * 4;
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

#[cfg(test)]
mod tests {
    use super::*;
    use anc_core::{Point3, SceneGeometry};

    #[test]
    fn sound_field_updates_when_noise_source_moves() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<Image>>()
            .insert_resource(SceneState::new(SceneGeometry::default()))
            .insert_resource(SoundFieldState {
                source_phasor: (1.0, 0.0),
                source_rms: std::f64::consts::FRAC_1_SQRT_2,
                ..SoundFieldState::default()
            })
            .add_systems(Startup, setup_sound_field)
            .add_systems(Update, update_sound_field_texture);

        app.update();

        let tex_handle = app
            .world()
            .resource::<SoundFieldTextureHandle>()
            .image
            .clone();
        let before = app
            .world()
            .resource::<Assets<Image>>()
            .get(&tex_handle)
            .unwrap()
            .data
            .clone();

        app.world_mut()
            .resource_mut::<SceneState>()
            .geometry
            .noise_source = Point3::new(-0.15, 0.05, -0.25);

        app.update();

        let after = app
            .world()
            .resource::<Assets<Image>>()
            .get(&tex_handle)
            .unwrap()
            .data
            .clone();

        assert_ne!(
            before, after,
            "Sound field texture must update when noise_source moves"
        );
    }

    #[test]
    fn sound_field_white_noise_mode_computes_rms() {
        let mut app = App::new();
        let src_buf: Vec<f64> = (0..256)
            .map(|i| if i % 2 == 0 { 0.8 } else { -0.8 })
            .collect();
        let spk_buf = vec![0.0; 256];
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<Image>>()
            .insert_resource(SceneState::new(SceneGeometry::default()))
            .insert_resource(SoundFieldState {
                noise_type: NoiseType::WhiteNoise,
                source_buffer: src_buf,
                speaker_buffer: spk_buf,
                source_rms: 0.8,
                ..SoundFieldState::default()
            })
            .add_systems(Startup, setup_sound_field)
            .add_systems(Update, update_sound_field_texture);

        app.update();

        let tex_handle = app
            .world()
            .resource::<SoundFieldTextureHandle>()
            .image
            .clone();
        let data = &app
            .world()
            .resource::<Assets<Image>>()
            .get(&tex_handle)
            .unwrap()
            .data;
        // Verify non-uniform, non-empty heatmap was generated
        assert!(data.as_chunks::<4>().0.iter().any(|px| px[0] > 180));
    }
}
