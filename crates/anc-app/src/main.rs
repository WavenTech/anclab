mod simulation;
mod ui;

use anc_visualizer::AncVisualizerPlugin;
use bevy::prelude::*;
use bevy_egui::EguiPlugin;
use simulation::{simulation_tick_system, SimulationState};
use ui::{configure_egui_fonts, ui_system};

fn main() {
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.06, 0.075, 0.105)))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "anclab — 3D ANC Lab".to_string(),
                resolution: (1360.0_f32, 840.0_f32).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(EguiPlugin)
        .add_plugins(AncVisualizerPlugin)
        .init_resource::<SimulationState>()
        .add_systems(Startup, configure_egui_fonts)
        .add_systems(Update, (simulation_tick_system, ui_system))
        .run();
}
