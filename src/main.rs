#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod annotation;
mod app;
mod core;
mod export;
mod files;
mod lettering;
mod mannequin;
mod render;
mod shapes;
mod ui;
mod worker;

use std::sync::Arc;

use eframe::{egui, egui_wgpu};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Kamae")
            .with_app_id("kamae")
            .with_decorations(false)
            .with_inner_size([1170.0, 760.0])
            .with_min_inner_size([520.0, 360.0]),
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "Kamae",
        options,
        Box::new(|context| Ok(Box::new(app::App::new(context)?))),
    )
}

fn wgpu_options() -> egui_wgpu::WgpuConfiguration {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.power_preference =
        wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::LowPower);
    let base = setup.device_descriptor;
    setup.device_descriptor = Arc::new(move |adapter| wgpu::DeviceDescriptor {
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..base(adapter)
    });
    egui_wgpu::WgpuConfiguration {
        surface: egui_wgpu::SurfaceConfig::LOW_LATENCY,
        wgpu_setup: setup.into(),
        ..Default::default()
    }
}
