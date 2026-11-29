use crate::simulation::SimulationState;
use anc_core::{NoiseType, Point3, SceneGeometry};
use anc_visualizer::{point3_to_vec3, DraggableKind, SceneState, SoundFieldState};
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

const BG_PANEL: egui::Color32 = egui::Color32::from_rgb(17, 20, 27);
const BG_CARD: egui::Color32 = egui::Color32::from_rgb(25, 30, 41);
const BORDER_SUBTLE: egui::Color32 = egui::Color32::from_rgb(42, 49, 66);
const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(140, 152, 175);
const ACCENT_CYAN: egui::Color32 = egui::Color32::from_rgb(56, 189, 248);
const ACCENT_GREEN: egui::Color32 = egui::Color32::from_rgb(52, 211, 153);
const ACCENT_RED: egui::Color32 = egui::Color32::from_rgb(248, 113, 113);
const ACCENT_AMBER: egui::Color32 = egui::Color32::from_rgb(251, 191, 36);

/// Load a system CJK font and apply a clean dark studio theme.
pub fn configure_egui_fonts(mut contexts: EguiContexts) {
    let ctx = contexts.ctx_mut();

    // 1. Load system CJK font (prefer STHeiti / Arial Unicode for balanced vertical metrics in egui)
    let candidate_paths = [
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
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
                .insert(0, "system_cjk".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, "system_cjk".to_owned());
            ctx.set_fonts(fonts);
            break;
        }
    }

    // 2. Apply refined dark studio visuals
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = egui::Color32::from_rgb(13, 16, 22);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER_SUBTLE);

    visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(33, 40, 56);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(33, 40, 56);
    visuals.widgets.inactive.bg_stroke =
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(52, 62, 84));
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(46, 56, 78);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(46, 56, 78);
    visuals.widgets.hovered.bg_stroke =
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(80, 100, 135));
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.active.weak_bg_fill = egui::Color32::from_rgb(32, 95, 138);
    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(32, 95, 138);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT_CYAN);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);

    visuals.selection.bg_fill = egui::Color32::from_rgba_unmultiplied(56, 189, 248, 55);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, ACCENT_CYAN);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 26.0;
    style.spacing.slider_width = 122.0;
    ctx.set_style(style);
}

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(8.0)
        .inner_margin(10.0)
}

pub fn ui_system(
    mut contexts: EguiContexts,
    mut sim: ResMut<SimulationState>,
    mut scene_state: ResMut<SceneState>,
    mut sf_state: ResMut<SoundFieldState>,
    camera_q: Query<(&Camera, &GlobalTransform)>,
) {
    let ctx = contexts.ctx_mut();

    // Left panel: Compact controls
    egui::SidePanel::left("control_panel")
        .default_width(305.0)
        .resizable(true)
        .frame(egui::Frame::new().fill(BG_PANEL).inner_margin(10.0))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                // Header + help tooltip
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("anclab")
                            .size(18.0)
                            .strong()
                            .color(egui::Color32::WHITE),
                    );
                    ui.label(egui::RichText::new("3D ANC").size(12.0).color(ACCENT_CYAN));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("?").color(TEXT_MUTED))
                            .on_hover_text(
                                "左键拖拽球体: 移动位置\n右键拖拽: 旋转视角\n中键/Shift+右键: 平移\n滚轮: 缩放",
                            );
                    });
                });
                ui.add_space(4.0);

                // 1. Transport & Global Sample Rate Card
                card_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (btn_text, btn_fill, btn_stroke) = if sim.running {
                            (
                                "暂停",
                                egui::Color32::from_rgb(155, 52, 58),
                                egui::Color32::from_rgb(220, 95, 100),
                            )
                        } else {
                            (
                                "开始",
                                egui::Color32::from_rgb(26, 118, 86),
                                egui::Color32::from_rgb(52, 195, 142),
                            )
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(btn_text)
                                        .size(13.0)
                                        .color(egui::Color32::WHITE),
                                )
                                .fill(btn_fill)
                                .stroke(egui::Stroke::new(1.0_f32, btn_stroke))
                                .corner_radius(6.0)
                                .min_size(egui::vec2(60.0, 28.0)),
                            )
                            .clicked()
                        {
                            sim.running = !sim.running;
                        }
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("单步").size(13.0))
                                    .corner_radius(6.0)
                                    .min_size(egui::vec2(50.0, 28.0)),
                            )
                            .clicked()
                        {
                            sim.running = false;
                            sim.apply_configs(&scene_state.geometry);
                            sim.step_n(128);
                        }
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("重置").size(13.0))
                                    .corner_radius(6.0)
                                    .min_size(egui::vec2(50.0, 28.0)),
                            )
                            .clicked()
                        {
                            sim.reset();
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!("{} pts", sim.total_samples))
                                    .size(11.0)
                                    .color(TEXT_MUTED),
                            );
                        });
                    });
                    ui.add_space(4.0);
                    ui.add(
                        egui::Slider::new(&mut sim.fxlms_config.sample_rate, 4000.0..=48000.0)
                            .step_by(1000.0)
                            .text("采样率 Hz"),
                    );
                });

                ui.add_space(6.0);

                // 2. Noise Source Card
                card_frame().show(ui, |ui| {
                    ui.strong("噪音声源");
                    ui.separator();

                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut sim.signal_config.noise_type,
                            NoiseType::Sine,
                            "正弦波",
                        );
                        ui.selectable_value(
                            &mut sim.signal_config.noise_type,
                            NoiseType::WhiteNoise,
                            "白噪声",
                        );
                    });

                    match sim.signal_config.noise_type {
                        NoiseType::Sine => {
                            let mut freq = sim.signal_config.frequency_hz;
                            if ui
                                .add(egui::Slider::new(&mut freq, 80.0..=2000.0).text("频率 Hz"))
                                .changed()
                            {
                                sim.signal_config.frequency_hz = freq;
                            }
                        }
                        NoiseType::WhiteNoise => {
                            ui.horizontal(|ui| {
                                ui.label("种子");
                                ui.add(egui::DragValue::new(&mut sim.signal_config.seed));
                            });
                        }
                    }

                    ui.add(
                        egui::Slider::new(&mut sim.signal_config.amplitude, 0.05..=2.0)
                            .text("幅度"),
                    );
                });

                ui.add_space(6.0);

                // 3. ANC Algorithm Card
                card_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong("ANC 算法");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut sim.fxlms_config.anc_enabled, "ANC 开关");
                        });
                    });
                    ui.separator();

                    ui.add(
                        egui::Slider::new(&mut sim.fxlms_config.mu, 0.001..=0.5)
                            .logarithmic(true)
                            .text("学习率 μ"),
                    );
                    let mut taps = sim.fxlms_config.filter_len;
                    if ui
                        .add(egui::Slider::new(&mut taps, 8..=256).text("FIR 阶数"))
                        .changed()
                    {
                        sim.fxlms_config.filter_len = taps;
                    }

                    egui::CollapsingHeader::new(
                        egui::RichText::new("次级路径误差").color(TEXT_MUTED),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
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
                            .text("延迟误差"),
                        );
                    });
                });

                ui.add_space(6.0);

                // 4. Controls Card (objects + 3D sound field slice, default open, one row per item)
                card_frame().show(ui, |ui| {
                    let scene = &mut *scene_state;
                    let id = ui.make_persistent_id("scene_controls_header");
                    let mut state =
                        egui::collapsing_header::CollapsingState::load_with_default_open(
                            ui.ctx(),
                            id,
                            true,
                        );
                    ui.horizontal(|ui| {
                        state.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
                        ui.strong("控件");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(egui::RichText::new("重置").size(12.0))
                                        .corner_radius(6.0)
                                        .min_size(egui::vec2(46.0, 24.0)),
                                )
                                .clicked()
                            {
                                scene.geometry = SceneGeometry::default();
                                scene.visible = [true; 4];
                                sf_state.enabled = true;
                                sf_state.slice_y = -0.04;
                            }
                        });
                    });
                    state.show_body_unindented(ui, |ui| {
                        ui.add_space(4.0);
                        point3_row(
                            ui,
                            "噪声源",
                            ACCENT_RED,
                            &mut scene.visible[DraggableKind::NoiseSource.index()],
                            &mut scene.geometry.noise_source,
                            DraggableKind::NoiseSource,
                            &mut scene.selected,
                        );
                        point3_row(
                            ui,
                            "参考麦",
                            ACCENT_CYAN,
                            &mut scene.visible[DraggableKind::ReferenceMic.index()],
                            &mut scene.geometry.ref_mic,
                            DraggableKind::ReferenceMic,
                            &mut scene.selected,
                        );
                        point3_row(
                            ui,
                            "扬声器",
                            ACCENT_AMBER,
                            &mut scene.visible[DraggableKind::Speaker.index()],
                            &mut scene.geometry.speaker,
                            DraggableKind::Speaker,
                            &mut scene.selected,
                        );
                        point3_row(
                            ui,
                            "误差麦",
                            ACCENT_GREEN,
                            &mut scene.visible[DraggableKind::ErrorMic.index()],
                            &mut scene.geometry.error_mic,
                            DraggableKind::ErrorMic,
                            &mut scene.selected,
                        );

                        // 3D Sound Field Slice row (no divider, same visibility-icon pattern)
                        ui.horizontal(|ui| {
                            visibility_icon_button(ui, &mut sf_state.enabled, ACCENT_CYAN);
                            ui.add_sized(
                                [46.0, 20.0],
                                egui::Label::new(
                                    egui::RichText::new("声场切片").size(12.0).color(
                                        if sf_state.enabled {
                                            egui::Color32::from_gray(225)
                                        } else {
                                            TEXT_MUTED
                                        },
                                    ),
                                ),
                            );
                            ui.add_enabled(
                                sf_state.enabled,
                                egui::DragValue::new(&mut sf_state.slice_y)
                                    .prefix("y ")
                                    .suffix(" m")
                                    .speed(0.005)
                                    .range(-0.25..=0.25),
                            );
                        });
                    });
                });
            });
        });

    // Right panel: Hero KPI + Clean Plots
    egui::SidePanel::right("results_panel")
        .default_width(305.0)
        .resizable(true)
        .frame(egui::Frame::new().fill(BG_PANEL).inner_margin(10.0))
        .show(ctx, |ui| {
            // Hero Metric Card
            card_frame().show(ui, |ui| {
                let color = if sim.reduction_db > 1.0 {
                    ACCENT_GREEN
                } else {
                    ACCENT_AMBER
                };
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{:+.1} dB", sim.reduction_db))
                            .size(28.0)
                            .strong()
                            .color(color),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("相对降噪量")
                                .size(12.0)
                                .color(TEXT_MUTED),
                        )
                        .on_hover_text("20·log10(RMS_off / RMS_on)，非绝对 dB SPL");
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("OFF  {:.4}", sim.rms_off))
                            .size(12.0)
                            .color(ACCENT_RED),
                    );
                    ui.add_space(12.0);
                    ui.label(
                        egui::RichText::new(format!("ON  {:.4}", sim.rms_on))
                            .size(12.0)
                            .color(ACCENT_GREEN),
                    );
                });

                ui.add_space(6.0);
                let c = sim.causality;
                if !c.is_causal {
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgba_unmultiplied(248, 113, 113, 35))
                        .stroke(egui::Stroke::new(1.0_f32, ACCENT_RED))
                        .corner_radius(6.0)
                        .inner_margin(6.0)
                        .show(ui, |ui| {
                            ui.colored_label(
                                ACCENT_RED,
                                "⚠ 当前空间布局可能不满足前馈 ANC 的因果性条件，降噪效果可能受限。",
                            );
                        });
                } else {
                    ui.colored_label(
                        ACCENT_GREEN,
                        format!("● 因果裕度 {:+.2} ms", c.margin_seconds * 1000.0),
                    )
                    .on_hover_text(format!(
                        "噪声→参考麦: {:.3} ms\n噪声→误差麦: {:.3} ms\n扬声器→误差麦: {:.3} ms",
                        c.t_noise_to_ref * 1000.0,
                        c.t_noise_to_err * 1000.0,
                        c.t_speaker_to_err * 1000.0
                    ));
                }
            });

            ui.add_space(8.0);

            // Convergence Curve Card
            card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("收敛曲线");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("● ON").size(11.0).color(ACCENT_GREEN));
                        ui.label(egui::RichText::new("● OFF").size(11.0).color(ACCENT_RED));
                    });
                });
                draw_convergence_plot(ui, &sim);
            });

            ui.add_space(8.0);

            // Frequency-Reduction Curve Card
            card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("频率响应");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("dB / Hz").size(11.0).color(TEXT_MUTED));
                    });
                });
                draw_frequency_plot(ui, &sim);
            });
        });

    // Clean 3D floating labels
    if let Ok((camera, cam_transform)) = camera_q.get_single() {
        draw_3d_labels(ctx, camera, cam_transform, &scene_state);
    }

    scene_state.pointer_over_ui = ctx.is_pointer_over_area() || ctx.wants_pointer_input();
}

fn visibility_icon_button(ui: &mut egui::Ui, visible: &mut bool, active_color: egui::Color32) {
    let (icon, color) = if *visible {
        ("◉", active_color)
    } else {
        ("○", TEXT_MUTED)
    };
    let resp = ui
        .add(
            egui::Button::new(egui::RichText::new(icon).size(13.0).color(color))
                .frame(false)
                .min_size(egui::vec2(18.0, 20.0)),
        )
        .on_hover_text(if *visible {
            "点击隐藏"
        } else {
            "点击显示"
        });
    if resp.clicked() {
        *visible = !*visible;
    }
}

fn point3_row(
    ui: &mut egui::Ui,
    label: &str,
    dot_color: egui::Color32,
    visible: &mut bool,
    p: &mut Point3,
    kind: DraggableKind,
    selected: &mut Option<DraggableKind>,
) {
    let is_sel = *selected == Some(kind);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        visibility_icon_button(ui, visible, dot_color);
        let text_color = if *visible {
            if is_sel {
                egui::Color32::WHITE
            } else {
                egui::Color32::from_gray(225)
            }
        } else {
            TEXT_MUTED
        };
        if ui
            .add_sized(
                [46.0, 20.0],
                egui::SelectableLabel::new(
                    is_sel,
                    egui::RichText::new(label).size(12.0).color(text_color),
                ),
            )
            .clicked()
        {
            *selected = Some(kind);
        }
        ui.add(
            egui::DragValue::new(&mut p.x)
                .prefix("x ")
                .speed(0.005)
                .range(-1.5..=1.5),
        );
        ui.add(
            egui::DragValue::new(&mut p.y)
                .prefix("y ")
                .speed(0.005)
                .range(-0.5..=0.5),
        );
        ui.add(
            egui::DragValue::new(&mut p.z)
                .prefix("z ")
                .speed(0.005)
                .range(-1.5..=1.5),
        );
    });
}

fn draw_convergence_plot(ui: &mut egui::Ui, sim: &SimulationState) {
    let desired_size = egui::vec2(ui.available_width(), 145.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 6.0, egui::Color32::from_rgb(14, 17, 24));
    painter.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    // Subtle horizontal gridlines
    for i in 1..4 {
        let y = rect.top() + rect.height() * (i as f32 / 4.0);
        painter.line_segment(
            [
                egui::pos2(rect.left() + 4.0, y),
                egui::pos2(rect.right() - 4.0, y),
            ],
            egui::Stroke::new(0.5_f32, egui::Color32::from_rgb(30, 36, 50)),
        );
    }

    let history = &sim.convergence_history;
    if history.len() < 2 {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "点击“开始”运行",
            egui::FontId::proportional(12.0),
            TEXT_MUTED,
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
            rect.bottom() - 8.0 - ty * (rect.height() - 16.0),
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
        egui::Stroke::new(1.5_f32, ACCENT_RED),
    ));
    painter.add(egui::Shape::line(
        on_pts,
        egui::Stroke::new(2.0_f32, ACCENT_GREEN),
    ));
}

fn draw_frequency_plot(ui: &mut egui::Ui, sim: &SimulationState) {
    let desired_size = egui::vec2(ui.available_width(), 155.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 6.0, egui::Color32::from_rgb(14, 17, 24));
    painter.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    let bins = &sim.frequency_bins;
    if bins.len() < 2 {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "等待 FFT 数据",
            egui::FontId::proportional(12.0),
            TEXT_MUTED,
        );
        return;
    }

    let max_freq = (sim.fxlms_config.sample_rate * 0.5).min(4000.0);
    let min_db = -10.0f64;
    let max_db = 40.0f64;

    // 0 dB reference line
    let zero_y =
        rect.bottom() - 14.0 - ((0.0 - min_db) / (max_db - min_db)) as f32 * (rect.height() - 24.0);
    painter.line_segment(
        [
            egui::pos2(rect.left() + 6.0, zero_y),
            egui::pos2(rect.right() - 6.0, zero_y),
        ],
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(55, 65, 85)),
    );

    let pts: Vec<egui::Pos2> = bins
        .iter()
        .filter(|b| b.freq_hz <= max_freq)
        .map(|b| {
            let tx = (b.freq_hz / max_freq).clamp(0.0, 1.0) as f32;
            let ty = ((b.reduction_db - min_db) / (max_db - min_db)).clamp(0.0, 1.0) as f32;
            egui::pos2(
                rect.left() + 8.0 + tx * (rect.width() - 16.0),
                rect.bottom() - 14.0 - ty * (rect.height() - 24.0),
            )
        })
        .collect();

    if pts.len() >= 2 {
        painter.add(egui::Shape::line(
            pts,
            egui::Stroke::new(1.8_f32, ACCENT_CYAN),
        ));
    }

    painter.text(
        rect.left_bottom() + egui::vec2(6.0, -3.0),
        egui::Align2::LEFT_BOTTOM,
        "0 Hz",
        egui::FontId::proportional(10.0),
        TEXT_MUTED,
    );
    painter.text(
        rect.right_bottom() + egui::vec2(-6.0, -3.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("{:.0} Hz", max_freq),
        egui::FontId::proportional(10.0),
        TEXT_MUTED,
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
            Some(DraggableKind::NoiseSource),
            "Noise",
            point3_to_vec3(scene_state.geometry.noise_source) + Vec3::Y * 0.036,
            ACCENT_RED,
        ),
        (
            Some(DraggableKind::ReferenceMic),
            "Ref",
            point3_to_vec3(scene_state.geometry.ref_mic) + Vec3::Y * 0.022,
            ACCENT_CYAN,
        ),
        (
            Some(DraggableKind::Speaker),
            "Spk",
            point3_to_vec3(scene_state.geometry.speaker) + Vec3::Y * 0.024,
            ACCENT_AMBER,
        ),
        (
            Some(DraggableKind::ErrorMic),
            "Err",
            point3_to_vec3(scene_state.geometry.error_mic) + Vec3::Y * 0.022,
            ACCENT_GREEN,
        ),
    ];

    for (kind, short_name, world_pos, color) in items {
        if let Some(k) = kind {
            if !scene_state.is_visible(k) {
                continue;
            }
        }
        if let Ok(screen_pos) = camera.world_to_viewport(cam_transform, world_pos) {
            let is_sel = scene_state.selected == kind;
            let text = if is_sel {
                format!(
                    "{} ({:.2}, {:.2}, {:.2})",
                    short_name, world_pos.x, world_pos.y, world_pos.z
                )
            } else {
                short_name.to_string()
            };
            painter.text(
                egui::pos2(screen_pos.x, screen_pos.y),
                egui::Align2::CENTER_BOTTOM,
                text,
                egui::FontId::proportional(if is_sel { 12.0 } else { 11.0 }),
                color,
            );
        }
    }
}
