use anc_core::{
    compute_frequency_reduction, extract_complex_phasor, reduction_db, rms, CausalityReport,
    FrequencyBin, FxLmsConfig, FxLmsController, SceneGeometry, SignalConfig, SignalGenerator,
};
use anc_visualizer::{SceneState, SoundFieldState};
use bevy::prelude::*;
use std::collections::VecDeque;

const SIGNAL_HISTORY_CAP: usize = 2048;
const CONVERGENCE_CAP: usize = 240;

#[derive(Debug, Clone, Copy)]
pub struct ConvergencePoint {
    pub rms_off: f64,
    pub rms_on: f64,
}

#[derive(Resource)]
pub struct SimulationState {
    pub running: bool,
    pub samples_per_frame: usize,
    pub signal_config: SignalConfig,
    pub fxlms_config: FxLmsConfig,
    pub generator: SignalGenerator,
    pub controller: FxLmsController,
    pub causality: CausalityReport,

    pub total_samples: u64,
    pub src_history: VecDeque<f64>,
    pub d_history: VecDeque<f64>,
    pub y_history: VecDeque<f64>,
    pub e_history: VecDeque<f64>,

    pub convergence_history: VecDeque<ConvergencePoint>,
    pub frequency_bins: Vec<FrequencyBin>,

    pub rms_off: f64,
    pub rms_on: f64,
    pub reduction_db: f64,
}

impl Default for SimulationState {
    fn default() -> Self {
        let geometry = SceneGeometry::default();
        let signal_config = SignalConfig::default();
        let fxlms_config = FxLmsConfig::default();
        let causality = geometry.check_causality();
        Self {
            running: false,
            samples_per_frame: 256,
            generator: SignalGenerator::new(signal_config.clone()),
            controller: FxLmsController::new(fxlms_config.clone(), geometry),
            signal_config,
            fxlms_config,
            causality,
            total_samples: 0,
            src_history: VecDeque::with_capacity(SIGNAL_HISTORY_CAP),
            d_history: VecDeque::with_capacity(SIGNAL_HISTORY_CAP),
            y_history: VecDeque::with_capacity(SIGNAL_HISTORY_CAP),
            e_history: VecDeque::with_capacity(SIGNAL_HISTORY_CAP),
            convergence_history: VecDeque::with_capacity(CONVERGENCE_CAP),
            frequency_bins: Vec::new(),
            rms_off: 0.0,
            rms_on: 0.0,
            reduction_db: 0.0,
        }
    }
}

impl SimulationState {
    pub fn reset(&mut self) {
        self.generator.reset();
        self.controller.reset();
        self.total_samples = 0;
        self.src_history.clear();
        self.d_history.clear();
        self.y_history.clear();
        self.e_history.clear();
        self.convergence_history.clear();
        self.frequency_bins.clear();
        self.rms_off = 0.0;
        self.rms_on = 0.0;
        self.reduction_db = 0.0;
    }

    pub fn apply_configs(&mut self, geometry: &SceneGeometry) {
        if self.controller.config().sample_rate != self.fxlms_config.sample_rate {
            self.reset();
        }
        self.signal_config.sample_rate = self.fxlms_config.sample_rate;
        self.generator.update_config(self.signal_config.clone());
        self.controller.update_config(self.fxlms_config.clone());
        self.controller.update_geometry(geometry.clone());
        self.causality = geometry.check_causality();
    }

    pub fn step_n(&mut self, count: usize) {
        for _ in 0..count {
            let s = self.generator.next_sample();
            let out = self.controller.step(s);
            self.total_samples += 1;

            push_capped(&mut self.src_history, out.source, SIGNAL_HISTORY_CAP);
            push_capped(&mut self.d_history, out.d_primary, SIGNAL_HISTORY_CAP);
            push_capped(&mut self.y_history, out.y_speaker, SIGNAL_HISTORY_CAP);
            push_capped(&mut self.e_history, out.e_error, SIGNAL_HISTORY_CAP);

            if self.total_samples.is_multiple_of(128) {
                let d_win = tail_slice(&self.d_history, 256);
                let e_win = tail_slice(&self.e_history, 256);
                let r_off = rms(&d_win);
                let r_on = rms(&e_win);
                self.rms_off = r_off;
                self.rms_on = r_on;
                self.reduction_db = reduction_db(r_off, r_on);

                if self.convergence_history.len() >= CONVERGENCE_CAP {
                    self.convergence_history.pop_front();
                }
                self.convergence_history.push_back(ConvergencePoint {
                    rms_off: r_off,
                    rms_on: r_on,
                });
            }
        }

        // Refresh frequency-reduction curve if we have enough samples
        if self.d_history.len() >= 256 {
            let d_vec: Vec<f64> = self.d_history.iter().copied().collect();
            let e_vec: Vec<f64> = self.e_history.iter().copied().collect();
            self.frequency_bins =
                compute_frequency_reduction(&d_vec, &e_vec, self.fxlms_config.sample_rate);
        }
    }

    pub fn update_sound_field(&self, sf: &mut SoundFieldState) {
        sf.noise_type = self.signal_config.noise_type;
        sf.sine_frequency_hz = self.signal_config.frequency_hz;
        sf.sample_rate = self.fxlms_config.sample_rate;

        if self.src_history.len() >= 128 {
            let src_vec = tail_slice(&self.src_history, 512);
            let y_vec = tail_slice(&self.y_history, 512);
            sf.source_rms = rms(&src_vec);
            sf.source_phasor = extract_complex_phasor(
                &src_vec,
                self.signal_config.frequency_hz,
                self.fxlms_config.sample_rate,
            );
            sf.speaker_phasor = extract_complex_phasor(
                &y_vec,
                self.signal_config.frequency_hz,
                self.fxlms_config.sample_rate,
            );
            sf.source_buffer = src_vec;
            sf.speaker_buffer = y_vec;
        } else {
            sf.source_rms = 0.0;
            sf.source_phasor = (0.0, 0.0);
            sf.speaker_phasor = (0.0, 0.0);
            sf.source_buffer.clear();
            sf.speaker_buffer.clear();
        }
    }
}

fn push_capped(buf: &mut VecDeque<f64>, val: f64, cap: usize) {
    if buf.len() >= cap {
        buf.pop_front();
    }
    buf.push_back(val);
}

fn tail_slice(buf: &VecDeque<f64>, max_len: usize) -> Vec<f64> {
    let len = buf.len().min(max_len);
    buf.iter().skip(buf.len() - len).copied().collect()
}

pub fn simulation_tick_system(
    mut sim: ResMut<SimulationState>,
    scene_state: Res<SceneState>,
    mut sf_state: ResMut<SoundFieldState>,
) {
    sim.apply_configs(&scene_state.geometry);
    if sim.running {
        let n = sim.samples_per_frame;
        sim.step_n(n);
    }
    sim.update_sound_field(&mut sf_state);
}
