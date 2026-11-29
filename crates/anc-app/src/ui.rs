use crate::simulation::SimulationState;
use anc_core::{NoiseType, Point3, SceneGeometry};
use anc_visualizer::{point3_to_vec3, DraggableKind, SceneState, SoundFieldState};
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

/// Load a system CJK font so Chinese UI labels render cleanly instead of tofu boxes.
pub fn configure_egui_fonts(mut contexts: EguiContexts) {
    let ctx = contexts.ctx_mut();
    let candidate_paths = [
        // macOS
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        // Linux
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        // Windows
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\simhei.ttf",
    ];

    for path in candidate_paths {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "system_cjk".to_owned(),
                egui::FontData::from_owned(bytes).into(),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("system_cjk".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("system_cjk".to_owned());
            ctx.set_fonts(fonts);
            return;
        }
    }
}

pub fn ui_system(
    mut contexts: EguiContexts,
    mut sim: ResMut<SimulationState>,
    mut scene_state: ResMut<SceneState>,
    mut sf_state: ResMut<SoundFieldState>,
    camera_q: Query<(&Camera, &GlobalTransform)>,
) {
    let ctx = contexts.ctx_mut();

    // Left panel: Experiment controls, Noise, ANC, Geometry, Sound Field
    egui::SidePanel::left("control_panel")
        .default_width(300.0)
        .resizable(true)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("anclab — 3D ANC Lab");
                ui.separator();

                // 1. Experiment Controls
                ui.strong("实验控制");
                ui.horizontal(|ui| {
                    let toggle_label = if sim.running { "暂停" } else { "开始" };
                    if ui.button(toggle_label).clicked() {
                        sim.running = !sim.running;
                    }
                    if ui.button("单步 (+128)").clicked() {
                        sim.running = false;
                        sim.apply_configs(&scene_state.geometry);
                        sim.step_n(128);
                    }
                    if ui.button("重置").clicked() {
                        sim.reset();
                    }
                });
                ui.label(format!("已运行样本数: {}", sim.total_samples));
                ui.separator();

                // 2. Causality Check
                ui.strong("前馈 ANC 因果性检查");
                let c = sim.causality;
                ui.label(format!(
                    "噪声→参考麦: {:.3} ms | 噪声→误差麦: {:.3} ms",
                    c.t_noise_to_ref * 1000.0,
                    c.t_noise_to_err * 1000.0
                ));
                ui.label(format!(
                    "扬声器→误差麦: {:.3} ms | 裕度: {:+.3} ms",
                    c.t_speaker_to_err * 1000.0,
                    c.margin_seconds * 1000.0
                ));
                if !c.is_causal {
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(130, 28, 28))
                        .inner_margin(6.0)
                        .corner_radius(4.0)
                        .show(ui, |ui| {
                            ui.colored_label(
                                egui::Color32::WHITE,
                                "⚠ 当前空间布局可能不满足前馈 ANC 的因果性条件，降噪效果可能受限。",
                            );
                        });
                } else {
                    ui.colored_label(
                        egui::Color32::from_rgb(90, 210, 120),
                        "✓ 满足前馈 ANC 因果性条件",
                    );
                }
                ui.separator();

                // 3. Noise Settings
                ui.strong("噪声设置");
                ui.horizontal(|ui| {
                    ui.label("类型:");
                    ui.selectable_value(&mut sim.signal_config.noise_type, NoiseType::Sine, "正弦波");
                    ui.selectable_value(
                        &mut sim.signal_config.noise_type,
                        NoiseType::WhiteNoise,
                        "白噪声",
                    );
                });
                if sim.signal_config.noise_type == NoiseType::Sine {
                    let mut freq = sim.signal_config.frequency_hz;
                    if ui
                        .add(egui::Slider::new(&mut freq, 80.0..=2000.0).text("频率 (Hz)"))
                        .changed()
                    {
                        sim.signal_config.frequency_hz = freq;
                        sf_state.frequency_hz = freq;
                    }
                }
                ui.add(
                    egui::Slider::new(&mut sim.signal_config.amplitude, 0.05..=2.0).text("幅度"),
                );
                ui.horizontal(|ui| {
                    ui.label("随机种子:");
                    ui.add(egui::DragValue::new(&mut sim.signal_config.seed));
                });
                ui.separator();

                // 4. ANC Settings
                ui.strong("ANC (FxLMS) 设置");
                ui.checkbox(&mut sim.fxlms_config.anc_enabled, "启用 ANC 主动降噪");
                ui.add(
                    egui::Slider::new(&mut sim.fxlms_config.mu, 0.001..=0.5)
                        .logarithmic(true)
                        .text("学习率 μ"),
                );
                let mut taps = sim.fxlms_config.filter_len;
                if ui
                    .add(egui::Slider::new(&mut taps, 8..=256).text("FIR 长度 (taps)"))
                    .changed()
                {
                    sim.fxlms_config.filter_len = taps;
                }
                ui.add(
                    egui::Slider::new(&mut sim.fxlms_config.sample_rate, 4000.0..=48000.0)
                        .step_by(1000.0)
                        .text("采样率 (Hz)"),
                );
                ui.label("次级路径估计误差:");
                ui.add(
                    egui::Slider::new(
                        &mut sim.fxlms_config.secondary_path_error.gain_scale,
                        0.2..=2.0,
                    )
                    .text("增益比例"),
                );
                ui.add(
                    egui::Slider::new(
                        &mut sim.fxlms_config.secondary_path_error.delay_error_samples,
                        -15.0..=15.0,
                    )
                    .text("延迟误差 (samples)"),
                );
                ui.separator();

                // 5. Spatial Settings (meters)
                let scene = &mut *scene_state;
                ui.horizontal(|ui| {
                    ui.strong("空间设置 (m)");
                    if ui.small_button("重置默认").clicked() {
                        scene.geometry = SceneGeometry::default();
                    }
                });
                point3_editor(
                    ui,
                    "噪声源 (红)",
                    &mut scene.geometry.noise_source,
                    DraggableKind::NoiseSource,
                    &mut scene.selected,
                );
                point3_editor(
                    ui,
                    "参考麦 (蓝)",
                    &mut scene.geometry.ref_mic,
                    DraggableKind::ReferenceMic,
                    &mut scene.selected,
                );
                point3_editor(
                    ui,
                    "扬声器 (黄)",
                    &mut scene.geometry.speaker,
                    DraggableKind::Speaker,
                    &mut scene.selected,
                );
                point3_editor(
                    ui,
                    "误差麦 (绿)",
                    &mut scene.geometry.error_mic,
                    DraggableKind::ErrorMic,
                    &mut scene.selected,
                );
                ui.separator();

                // 6. 3D Sound Field Visualization Settings
                ui.strong("3D 声场切片可视化");
                ui.checkbox(&mut sf_state.enabled, "显示声场切片平面");
                ui.horizontal(|ui| {
                    ui.label("状态:");
                    ui.selectable_value(&mut sf_state.show_anc_on, false, "ANC 关闭");
                    ui.selectable_value(&mut sf_state.show_anc_on, true, "ANC 开启");
                });
                ui.add(
                    egui::Slider::new(&mut sf_state.frequency_hz, 80.0..=2000.0)
                        .text("显示频率 (Hz)"),
                );
                ui.add(egui::Slider::new(&mut sf_state.slice_y, -0.25..=0.25).text("切片高度 Y (m)"));
                ui.small(
                    "注：该可视化采用单频自由场近似 p(r) = A·exp(-jkr)/r，非完整三维时域波动仿真，不代表真实耳机测量数据。",
                );
            });
        });

    // Right panel: Metrics & Real-time Plots
    egui::SidePanel::right("results_panel")
        .default_width(320.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.heading("实验结果");
            ui.separator();

            ui.label(format!("ANC 关闭 RMS (d): {:.5}", sim.rms_off));
            ui.label(format!("ANC 开启 RMS (e): {:.5}", sim.rms_on));
            let color = if sim.reduction_db > 1.0 {
                egui::Color32::from_rgb(80, 220, 120)
            } else {
                egui::Color32::from_rgb(230, 180, 70)
            };
            ui.colored_label(
                color,
                format!("相对降噪量: {:+.2} dB (非绝对 dB SPL)", sim.reduction_db),
            );
            ui.separator();

            ui.strong("FxLMS 收敛曲线 (RMS vs 样本)");
            draw_convergence_plot(ui, &sim);
            ui.add_space(10.0);

            ui.strong("频率—相对降噪量曲线 (dB vs Hz)");
            draw_frequency_plot(ui, &sim);
            ui.add_space(8.0);
            ui.small(
                "提示：左键拖拽彩色球体移动位置；右键拖拽旋转视角；中键/Shift+右键平移；滚轮缩放。",
            );
        });

    // 3D floating labels for scene objects
    if let Ok((camera, cam_transform)) = camera_q.get_single() {
        draw_3d_labels(ctx, camera, cam_transform, &scene_state);
    }

    scene_state.pointer_over_ui = ctx.is_pointer_over_area() || ctx.wants_pointer_input();
}

fn point3_editor(
    ui: &mut egui::Ui,
    label: &str,
    p: &mut Point3,
    kind: DraggableKind,
    selected: &mut Option<DraggableKind>,
) {
    let is_sel = *selected == Some(kind);
    ui.horizontal(|ui| {
        if ui.selectable_label(is_sel, label).clicked() {
            *selected = Some(kind);
        }
    });
    ui.horizontal(|ui| {
        ui.label("X:");
        ui.add(
            egui::DragValue::new(&mut p.x)
                .speed(0.005)
                .range(-1.5..=1.5),
        );
        ui.label("Y:");
        ui.add(
            egui::DragValue::new(&mut p.y)
                .speed(0.005)
                .range(-0.5..=0.5),
        );
        ui.label("Z:");
        ui.add(
            egui::DragValue::new(&mut p.z)
                .speed(0.005)
                .range(-1.5..=1.5),
        );
    });
}

fn draw_convergence_plot(ui: &mut egui::Ui, sim: &SimulationState) {
    let desired_size = egui::vec2(ui.available_width(), 150.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(20, 22, 28));
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0_f32, egui::Color32::from_gray(65)),
        egui::StrokeKind::Inside,
    );

    let history = &sim.convergence_history;
    if history.len() < 2 {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "点击“开始”运行仿真",
            egui::FontId::proportional(13.0),
            egui::Color32::GRAY,
        );
        return;
    }

    let max_rms = history
        .iter()
        .map(|p| p.rms_off.max(p.rms_on))
        .fold(1e-4f64, f64::max)
        * 1.1;

    let map_pt = |i: usize, val: f64| -> egui::Pos2 {
        let tx = i as f32 / (history.len() - 1) as f32;
        let ty = (val / max_rms).clamp(0.0, 1.0) as f32;
        egui::pos2(
            rect.left() + 8.0 + tx * (rect.width() - 16.0),
            rect.bottom() - 8.0 - ty * (rect.height() - 24.0),
        )
    };

    let off_pts: Vec<egui::Pos2> = history
        .iter()
        .enumerate()
        .map(|(i, p)| map_pt(i, p.rms_off))
        .collect();
    let on_pts: Vec<egui::Pos2> = history
        .iter()
        .enumerate()
        .map(|(i, p)| map_pt(i, p.rms_on))
        .collect();

    painter.add(egui::Shape::line(
        off_pts,
        egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(235, 95, 85)),
    ));
    painter.add(egui::Shape::line(
        on_pts,
        egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(70, 225, 125)),
    ));

    painter.text(
        rect.left_top() + egui::vec2(8.0, 4.0),
        egui::Align2::LEFT_TOP,
        "红: ANC关闭  绿: ANC开启",
        egui::FontId::proportional(11.0),
        egui::Color32::LIGHT_GRAY,
    );
}

fn draw_frequency_plot(ui: &mut egui::Ui, sim: &SimulationState) {
    let desired_size = egui::vec2(ui.available_width(), 160.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(20, 22, 28));
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0_f32, egui::Color32::from_gray(65)),
        egui::StrokeKind::Inside,
    );

    let bins = &sim.frequency_bins;
    if bins.len() < 2 {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "等待足够样本进行 FFT 分析",
            egui::FontId::proportional(13.0),
            egui::Color32::GRAY,
        );
        return;
    }

    let max_freq = (sim.fxlms_config.sample_rate * 0.5).min(4000.0);
    let min_db = -10.0f64;
    let max_db = 40.0f64;

    // 0 dB reference line
    let zero_y =
        rect.bottom() - 16.0 - ((0.0 - min_db) / (max_db - min_db)) as f32 * (rect.height() - 30.0);
    painter.line_segment(
        [
            egui::pos2(rect.left() + 6.0, zero_y),
            egui::pos2(rect.right() - 6.0, zero_y),
        ],
        egui::Stroke::new(1.0_f32, egui::Color32::from_gray(80)),
    );

    let pts: Vec<egui::Pos2> = bins
        .iter()
        .filter(|b| b.freq_hz <= max_freq)
        .map(|b| {
            let tx = (b.freq_hz / max_freq).clamp(0.0, 1.0) as f32;
            let ty = ((b.reduction_db - min_db) / (max_db - min_db)).clamp(0.0, 1.0) as f32;
            egui::pos2(
                rect.left() + 8.0 + tx * (rect.width() - 16.0),
                rect.bottom() - 16.0 - ty * (rect.height() - 30.0),
            )
        })
        .collect();

    if pts.len() >= 2 {
        painter.add(egui::Shape::line(
            pts,
            egui::Stroke::new(1.8_f32, egui::Color32::from_rgb(80, 190, 250)),
        ));
    }

    painter.text(
        rect.left_top() + egui::vec2(8.0, 4.0),
        egui::Align2::LEFT_TOP,
        "0 ~ 4000 Hz | -10 ~ +40 dB",
        egui::FontId::proportional(11.0),
        egui::Color32::LIGHT_GRAY,
    );
}

fn draw_3d_labels(
    ctx: &egui::Context,
    camera: &Camera,
    cam_transform: &GlobalTransform,
    scene_state: &SceneState,
) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("scene_3d_labels"),
    ));

    let items = [
        (
            "Head",
            Vec3::new(0.0, 0.125, 0.0),
            egui::Color32::from_rgb(220, 200, 180),
        ),
        (
            "Ear",
            Vec3::new(0.095, 0.045, 0.0),
            egui::Color32::from_rgb(220, 185, 165),
        ),
        (
            "Noise Source",
            point3_to_vec3(scene_state.geometry.noise_source) + Vec3::Y * 0.035,
            egui::Color32::from_rgb(255, 100, 90),
        ),
        (
            "Reference Mic",
            point3_to_vec3(scene_state.geometry.ref_mic) + Vec3::Y * 0.022,
            egui::Color32::from_rgb(90, 210, 255),
        ),
        (
            "Speaker",
            point3_to_vec3(scene_state.geometry.speaker) + Vec3::Y * 0.022,
            egui::Color32::from_rgb(255, 210, 80),
        ),
        (
            "Error Mic",
            point3_to_vec3(scene_state.geometry.error_mic) + Vec3::Y * 0.022,
            egui::Color32::from_rgb(90, 240, 130),
        ),
    ];

    for (name, world_pos, color) in items {
        if let Ok(screen_pos) = camera.world_to_viewport(cam_transform, world_pos) {
            let text = format!(
                "{} ({:.2}, {:.2}, {:.2})m",
                name, world_pos.x, world_pos.y, world_pos.z
            );
            painter.text(
                egui::pos2(screen_pos.x, screen_pos.y),
                egui::Align2::CENTER_BOTTOM,
                text,
                egui::FontId::proportional(11.0),
                color,
            );
        }
    }
}
