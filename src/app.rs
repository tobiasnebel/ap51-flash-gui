use std::path::PathBuf;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::{
    adapters::Adapter,
    backend::{Backend, Discovery, Event, FlashRequest},
    validation,
};

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Preferences {
    adapter_name: String,
    image_directory: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProcessState {
    Idle,
    Starting,
    Running,
    Stopping,
}

impl ProcessState {
    fn busy(self) -> bool {
        self != Self::Idle
    }
}

pub struct FlashApp {
    backend: Backend,
    preferences: Preferences,
    discovery: Option<Discovery>,
    discovering: bool,
    state: ProcessState,
    mac: String,
    image: Option<PathBuf>,
    status: String,
    error: Option<String>,
    output: String,
    log_revision: u64,
    log_truncated: bool,
    follow_output: bool,
    confirm_stop: bool,
    confirm_close: bool,
    close_after_stop: bool,
    focus_mac: bool,
}

impl FlashApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            backend: Backend::new(cc.egui_ctx.clone()),
            preferences: cc
                .storage
                .and_then(|storage| eframe::get_value(storage, "preferences"))
                .unwrap_or_default(),
            discovery: None,
            discovering: true,
            state: ProcessState::Idle,
            mac: String::new(),
            image: None,
            status: "Checking prerequisites and adapters …".into(),
            error: None,
            output: String::new(),
            log_revision: 0,
            log_truncated: false,
            follow_output: true,
            confirm_stop: false,
            confirm_close: false,
            close_after_stop: false,
            focus_mac: false,
        }
    }

    fn receive_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.backend.events.try_recv() {
            match event {
                Event::Discovered(result) => {
                    self.discovering = false;
                    match result {
                        Ok(found) => {
                            if !found
                                .adapters
                                .iter()
                                .any(|adapter| adapter.name == self.preferences.adapter_name)
                            {
                                self.preferences.adapter_name = if found.adapters.len() == 1 {
                                    found.adapters[0].name.clone()
                                } else {
                                    String::new()
                                };
                            }
                            self.discovery = Some(found);
                            self.status = "Ready".into();
                            self.error = None;
                        }
                        Err(error) => {
                            self.discovery = None;
                            self.status = "Prerequisites not met".into();
                            self.error = Some(error);
                        }
                    }
                }
                Event::Started => {
                    self.state = ProcessState::Running;
                    self.status = "CLI running – check the output for device status.".into();
                }
                Event::StartFailed(error) => {
                    self.state = ProcessState::Idle;
                    self.status = "Failed to start".into();
                    self.error = Some(error);
                }
                Event::Exited {
                    status,
                    stopped,
                    output_error,
                } => {
                    self.state = ProcessState::Idle;
                    self.confirm_stop = false;
                    self.confirm_close = false;
                    self.status = if stopped {
                        "CLI stopped".into()
                    } else {
                        format!("CLI exited ({status}) – check the output for the flash result.")
                    };
                    self.error =
                        output_error.map(|error| format!("Failed to read CLI output:\n{error}"));
                }
                Event::Error(error) => {
                    self.error = Some(error);
                    // Permit a new Stop request after an OS-level stop error.
                    if self.state == ProcessState::Stopping {
                        self.state = ProcessState::Running;
                    }
                }
            }
        }
        let log = self.backend.log.lock().expect("output lock");
        log.copy_if_changed(&mut self.log_revision, &mut self.output);
        self.log_truncated = log.truncated;
        if self.close_after_stop && !self.state.busy() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn start(&mut self) {
        let Ok(mac) = validation::normalize_mac(&self.mac) else {
            return;
        };
        let Some(image) = self.image.clone() else {
            return;
        };
        if let Err(error) = validation::validate_image(&image) {
            self.error = Some(error);
            return;
        }
        self.mac = mac.clone();
        self.backend.log.lock().expect("output lock").clear();
        self.error = None;
        self.state = ProcessState::Starting;
        self.status = "Starting CLI …".into();
        self.backend.start(FlashRequest {
            adapter_name: self.preferences.adapter_name.clone(),
            mac,
            image,
        });
    }

    fn stop(&mut self) {
        self.backend.stop();
        self.state = ProcessState::Stopping;
        self.status = "Stopping CLI …".into();
    }

    fn choose_image(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Select OpenWrt image")
            .add_filter("Firmware image", &["bin"])
            .add_filter("All files", &["*"]);
        if let Some(directory) = &self.preferences.image_directory {
            dialog = dialog.set_directory(directory);
        }
        if let Some(path) = dialog.pick_file() {
            self.preferences.image_directory = path.parent().map(ToOwned::to_owned);
            self.error = validation::validate_image(&path).err();
            self.image = Some(path);
        }
    }

    fn save_output(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Save CLI output")
            .set_file_name("ap51-flash.log")
            .add_filter("Log file", &["log", "txt"])
            .save_file()
        {
            // Snapshot after the dialog so output received while it was open is included.
            let result = std::fs::write(path, &self.backend.log.lock().expect("output lock").text);
            if let Err(error) = result {
                self.error = Some(format!("Failed to save output: {error}"));
            }
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let locked = self.state.busy() || self.discovering || self.discovery.is_none();
        egui::Grid::new("inputs")
            .num_columns(2)
            .spacing([16.0, 12.0])
            .show(ui, |ui| {
                ui.label("Ethernet adapter");
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!locked, |ui| {
                        let adapters = self
                            .discovery
                            .as_ref()
                            .map(|found| found.adapters.as_slice())
                            .unwrap_or_default();
                        let selected = adapters
                            .iter()
                            .find(|adapter| adapter.name == self.preferences.adapter_name)
                            .map(Adapter::label)
                            .unwrap_or_else(|| "Select an adapter …".into());
                        egui::ComboBox::from_id_salt("adapter")
                            .selected_text(&selected)
                            .width((ui.available_width() - 115.0).max(200.0))
                            .truncate()
                            .show_ui(ui, |ui| {
                                for adapter in adapters {
                                    ui.selectable_value(
                                        &mut self.preferences.adapter_name,
                                        adapter.name.clone(),
                                        adapter.label(),
                                    );
                                }
                            })
                            .response
                            .on_hover_text(selected);
                    });
                    if ui
                        .add_enabled(
                            !self.state.busy() && !self.discovering,
                            egui::Button::new("Refresh"),
                        )
                        .clicked()
                    {
                        self.discovering = true;
                        self.status = "Checking prerequisites and adapters …".into();
                        self.error = None;
                        self.backend.discover();
                    }
                });
                ui.end_row();

                ui.label("Target MAC");
                ui.add_enabled_ui(!locked, |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.mac)
                            .hint_text("AA:BB:CC:DD:EE:FF")
                            .desired_width(240.0),
                    );
                    if self.focus_mac {
                        response.request_focus();
                        self.focus_mac = false;
                    }
                    if response.lost_focus()
                        && let Ok(mac) = validation::normalize_mac(&self.mac)
                    {
                        self.mac = mac;
                    }
                    if !self.mac.is_empty()
                        && let Err(error) = validation::normalize_mac(&self.mac)
                    {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                });
                ui.end_row();

                ui.label("Firmware image");
                ui.add_enabled_ui(!locked, |ui| {
                    if ui.button("Select file …").clicked() {
                        self.choose_image();
                    }
                    let path = self
                        .image
                        .as_ref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| "No file selected".into());
                    ui.add(egui::Label::new(&path).wrap()).on_hover_text(path);
                });
                ui.end_row();
            });

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let can_start = !locked
                && !self.preferences.adapter_name.is_empty()
                && validation::normalize_mac(&self.mac).is_ok()
                && self.image.is_some();
            if ui
                .add_enabled(
                    can_start,
                    egui::Button::new("Start").min_size(egui::vec2(95.0, 30.0)),
                )
                .clicked()
            {
                self.start();
            }
            if ui
                .add_enabled(
                    self.state == ProcessState::Running,
                    egui::Button::new("Stop").min_size(egui::vec2(95.0, 30.0)),
                )
                .clicked()
            {
                self.confirm_stop = true;
            }
            if ui
                .add_enabled(!locked, egui::Button::new("Next device"))
                .clicked()
            {
                self.mac.clear();
                self.focus_mac = true;
            }
            if self.discovering
                || matches!(self.state, ProcessState::Starting | ProcessState::Stopping)
            {
                ui.spinner();
            }
        });
        ui.add_space(6.0);
        ui.label(&self.status);
        ui.small("Click Start before powering on the device or entering recovery mode. Flash status is not tracked.");
    }

    fn confirmation(&mut self, ctx: &egui::Context) {
        if !self.confirm_stop && !self.confirm_close {
            return;
        }
        let closing = self.confirm_close;
        egui::Modal::new(egui::Id::unique("stop_confirmation")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.heading(if closing { "Stop CLI and close window?" } else { "Stop CLI?" });
            ui.label("The GUI does not track the current flash phase. Interrupting a transfer may leave the device unusable. Check the CLI output first.");
            ui.label("Stop terminates the local process. It does not confirm that flashing succeeded.");
            ui.horizontal(|ui| {
                if ui.button("Keep running").clicked() { self.confirm_stop = false; self.confirm_close = false; }
                if ui.button(if closing { "Stop and close" } else { "Stop process" }).clicked() {
                    self.confirm_stop = false;
                    self.confirm_close = false;
                    self.close_after_stop = closing;
                    self.stop();
                }
            });
        });
    }
}

impl eframe::App for FlashApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive_events(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|input| input.viewport().close_requested()) && self.state.busy() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("ap51-flash");
            ui.label("Flash a router using a local firmware image");
            ui.add_space(10.0);
            self.controls(ui);
            if let Some(found) = &self.discovery {
                egui::CollapsingHeader::new("CLI details").show(ui, |ui| {
                    ui.label(&found.version);
                    ui.label(found.executable.display().to_string());
                });
            }
            if let Some(error) = &self.error {
                egui::ScrollArea::vertical().id_salt("error").max_height(110.0).show(ui, |ui| {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong("CLI output");
                if ui.add_enabled(!self.output.is_empty(), egui::Button::new("Copy")).clicked() { ctx.copy_text(self.output.clone()); }
                if ui.add_enabled(!self.output.is_empty(), egui::Button::new("Save …")).clicked() { self.save_output(); }
                ui.checkbox(&mut self.follow_output, "Follow output");
            });
            if self.log_truncated { ui.small("Only the latest 2 MiB are displayed and saved; older output has been discarded."); }
            egui::ScrollArea::both().id_salt("cli_output").auto_shrink([false, false])
                .stick_to_bottom(self.follow_output).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut self.output.as_str()).font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY).desired_rows(12));
                });
        });
        self.confirmation(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "preferences", &self.preferences);
    }
}
