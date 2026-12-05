#![windows_subsystem = "windows"]

mod app;
mod cal;
mod calc;
mod apps;
mod audio;
mod clip;
mod icon;
mod media;
mod player;
mod prayer;
mod store;
mod sys;
mod timers;
mod update;
mod usage;
mod weather;
mod watch;
mod win;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    // `g-islet --agent busy|ask|done|clear [name]` is called by AI-agent hooks; it only writes a state file.
    if args.get(1).map(String::as_str) == Some("--agent") {
        store::write_agent(args.get(2).map_or("done", String::as_str), args.get(3).map_or("", String::as_str));
        return Ok(());
    }
    // Started by an update: let the old copy quit first. Every start removes a replaced exe left behind.
    update::after_update((args.get(1).map(String::as_str) == Some("--after-update")).then(|| args.get(2).and_then(|p| p.parse().ok())).flatten());
    if !first_instance() {
        win::show_settings::request(); // already running: open its Settings instead
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("G-Islet")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_has_shadow(false)
            .with_inner_size([220.0, 36.0])
            .with_position([-1000.0, 0.0]) // moved to the top centre on the first frame
            .with_icon(egui::IconData { rgba: icon::icon_rgba(64), width: 64, height: 64 }),
        // Three windows (notch, Dock, Settings) each waiting for vsync made every frame wait up to three refreshes.
        wgpu_options: eframe::WgpuConfiguration {
            surface: eframe::SurfaceConfig { present_mode: eframe::wgpu::PresentMode::AutoNoVsync, desired_maximum_frame_latency: Some(1) },
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native("G-Islet", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

fn first_instance() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    // The handle is kept for the life of the process on purpose.
    unsafe {
        match CreateMutexW(None, true, windows::core::w!("Local\\G-Islet.SingleInstance")) {
            Ok(_) => GetLastError() != ERROR_ALREADY_EXISTS,
            Err(_) => true,
        }
    }
}
