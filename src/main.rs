#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod adapters;
mod app;
mod backend;
mod platform;
mod validation;

fn main() -> eframe::Result {
    if let Err(message) = platform::check_privileges() {
        rfd::MessageDialog::new()
            .set_title("ap51-flash GUI – Start nicht möglich")
            .set_description(&message)
            .set_level(rfd::MessageLevel::Error)
            .show();
        return Ok(());
    }

    eframe::run_native(
        "ap51-flash GUI",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_inner_size([860.0, 680.0])
                .with_min_inner_size([650.0, 500.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(app::FlashApp::new(cc)))),
    )
}
