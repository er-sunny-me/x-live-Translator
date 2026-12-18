mod audio;
mod config;
mod gemini;
mod logger;
mod updater;

use anyhow::Result;
use audio::virtual_driver_manager::{self, VirtualDriverState};
use config::{Config, Direction, MicOutput};
use eframe::egui;
use gemini::session::{CaptionEvent, CaptionKind, SessionType};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio::runtime::Runtime;
use tokio::sync::mpsc;

const MAX_CAPTIONS: usize = 200;

enum UiEvent {
    Ready(SessionType, bool),
    Caption(CaptionEvent),
    Status(String),
    Stopped(Option<String>),
}

pub fn main() -> eframe::Result<()> {
    logger::init();

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed to create tokio runtime"),
    );

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([660.0, 820.0])
            .with_min_inner_size([460.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Xtranslate",
        options,
        Box::new(|cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.selection.bg_fill = egui::Color32::from_rgb(180, 40, 40);
            visuals.hyperlink_color = egui::Color32::from_rgb(255, 80, 80);
            visuals.window_fill = egui::Color32::from_rgb(20, 15, 15);
            visuals.panel_fill = egui::Color32::from_rgb(20, 15, 15);

            visuals.widgets.noninteractive.bg_stroke.color = egui::Color32::from_rgb(80, 20, 20);
            visuals.widgets.inactive.bg_stroke.color = egui::Color32::from_rgb(100, 30, 30);
            visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(30, 15, 15);

            visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(50, 20, 20);
            visuals.widgets.hovered.bg_stroke.color = egui::Color32::from_rgb(200, 50, 50);

            visuals.widgets.active.bg_fill = egui::Color32::from_rgb(180, 40, 40);

            cc.egui_ctx.set_visuals(visuals);

            Box::new(LiveTransApp::new(rt)) as Box<dyn eframe::App>
        }),
    )
}

struct LiveTransApp {
    config: Config,
    rt: Arc<Runtime>,
    is_running: bool,
    ready: [bool; 2],
    stop_tx: Option<tokio::sync::oneshot::Sender<()>>,
    ui_rx: Option<mpsc::UnboundedReceiver<UiEvent>>,
    input_devices: Vec<String>,
    output_devices: Vec<String>,
    virtual_output_devices: Vec<String>,
    auto_mic_name: Option<String>,
    auto_output_name: Option<String>,
    driver_state: VirtualDriverState,
    status_message: Option<String>,
    captions: VecDeque<(String, String, egui::Color32)>,
    show_settings: bool,
    update: Arc<Mutex<Option<updater::UpdateInfo>>>,
    update_check_started: std::time::Instant,
}

impl LiveTransApp {
    fn new(rt: Arc<Runtime>) -> Self {
        let (config, status_message) = match Config::load() {
            Ok(c) => (c, None),
            Err(e) => (
                Config::default(),
                Some(format!(
                    "Settings could not be loaded: {e}. Saving will replace the existing settings."
                )),
            ),
        };
        let (input_devices, output_devices, virtual_output_devices) = Self::refresh_devices();
        let auto_mic_name = audio::devices::resolved_default_physical_input_name();
        let auto_output_name = audio::devices::resolved_default_physical_output_name();
        let driver_state = virtual_driver_manager::inspect_virtual_driver();
        // Direct-download builds check GitHub Releases once on start.
        // Store installs update through the Microsoft Store instead.
        let update: Arc<Mutex<Option<updater::UpdateInfo>>> = Arc::new(Mutex::new(None));
        {
            let slot = Arc::clone(&update);
            updater::check_in_background(move |info| {
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(info);
                }
            });
        }
        Self {
            config,
            rt,
            is_running: false,
            ready: [false; 2],
            stop_tx: None,
            ui_rx: None,
            input_devices,
            output_devices,
            virtual_output_devices,
            auto_mic_name,
            auto_output_name,
            driver_state,
            status_message,
            captions: VecDeque::with_capacity(MAX_CAPTIONS),
            show_settings: false,
            update,
            update_check_started: std::time::Instant::now(),
        }
    }

    fn refresh_devices() -> (Vec<String>, Vec<String>, Vec<String>) {
        let mut inputs = vec!["Default".to_string()];
        let mut outputs = vec!["Default".to_string()];
        let mut virtuals = vec!["Auto".to_string()];

        if let Ok(devices) = audio::devices::list_input_devices() {
            for dev in devices {
                if !dev.is_virtual {
                    inputs.push(dev.name);
                }
            }
        }
        if let Ok(devices) = audio::devices::list_output_devices() {
            for dev in devices {
                if dev.is_virtual {
                    virtuals.push(dev.name);
                } else {
                    outputs.push(dev.name);
                }
            }
        }
        (inputs, outputs, virtuals)
    }

    fn push_caption(&mut self, tag: &str, text: String, color: egui::Color32) {
        if self.captions.len() >= MAX_CAPTIONS {
            self.captions.pop_front();
        }
        self.captions.push_back((tag.to_string(), text, color));
    }

    fn connection_label(&self) -> &'static str {
        if self.stop_tx.is_none() {
            return "Stopping...";
        }
        if self.config.direction.mic() && self.config.echo_protection && audio::protecting_mic() {
            return "Translating - mic paused";
        }
        if self.config.direction.ready(self.ready) {
            return "Ready";
        }
        match self.ready {
            [true, true] => "Ready",
            [false, true] => "Mic ready | System offline",
            [true, false] => "System ready | Mic offline",
            _ => "Connecting...",
        }
    }

    fn start_translation(&mut self) {
        if self.is_running {
            return;
        }

        if let Err(e) = self.config.validate() {
            self.status_message = Some(format!("⚠️ {}", e));
            return;
        }

        if let Err(e) = self.config.save() {
            self.status_message = Some(format!("Settings save failed: {e}"));
            return;
        }
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let (ui_tx, ui_rx) = mpsc::unbounded_channel();

        self.stop_tx = Some(stop_tx);
        self.ui_rx = Some(ui_rx);
        self.is_running = true;
        self.ready = [false; 2];
        self.status_message = None;
        let config_clone = self.config.clone();
        let rt_clone = self.rt.clone();

        std::thread::spawn(move || {
            let _guard = rt_clone.enter();
            let err_msg =
                match run_translation_session(config_clone, rt_clone, stop_rx, ui_tx.clone()) {
                    Ok(()) => None,
                    Err(e) => {
                        logger::log_line("ERROR", &format!("Session error: {}", e));
                        Some(e.to_string())
                    }
                };
            let _ = ui_tx.send(UiEvent::Stopped(err_msg));
        });
    }

    fn stop_translation(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        self.ready = [false; 2];
        self.status_message = None;
        logger::log_line("SYS", "Translation stopped by user.");
    }

    fn drain_ui_events(&mut self) {
        let mut events = Vec::new();
        if let Some(ref mut rx) = self.ui_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        for ev in events {
            match ev {
                UiEvent::Caption(caption) => {
                    let (tag, color) = match (caption.session_type, caption.kind) {
                        (SessionType::Incoming, CaptionKind::InputSpeech) => {
                            ("[IN  HEARD]", egui::Color32::from_rgb(180, 210, 230))
                        }
                        (SessionType::Incoming, CaptionKind::Translation) => {
                            ("[IN  TRANS]", egui::Color32::from_rgb(100, 225, 255))
                        }
                        (SessionType::Outgoing, CaptionKind::InputSpeech) => {
                            ("[OUT YOU  ]", egui::Color32::from_rgb(190, 225, 190))
                        }
                        (SessionType::Outgoing, CaptionKind::Translation) => {
                            ("[OUT TRANS]", egui::Color32::from_rgb(120, 250, 140))
                        }
                    };
                    // Keep interactive PowerShell diagnostics without persisting speech.
                    if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                        println!("[{}] {} {}", logger::local_timestamp(), tag, caption.text);
                    }
                    self.push_caption(tag, caption.text, color);
                }
                UiEvent::Ready(kind, value) => self.ready[kind as usize] = value,
                UiEvent::Status(msg) => {
                    self.status_message = Some(msg);
                }
                UiEvent::Stopped(err) => {
                    self.is_running = false;
                    self.stop_tx = None;
                    if let Some(e) = err {
                        self.status_message = Some(format!("⚠️ {}", e));
                    }
                }
            }
        }
    }
}

impl eframe::App for LiveTransApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_ui_events();

        if self.is_running {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // Keep repainting briefly so the update banner can appear when the
        // background GitHub check finishes (it times out after 8 seconds).
        let update_pending = self
            .update
            .lock()
            .map(|guard| guard.is_none())
            .unwrap_or(false);
        if update_pending && self.update_check_started.elapsed() < std::time::Duration::from_secs(15)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(
                    egui::RichText::new("Xtranslate")
                        .size(24.0)
                        .color(egui::Color32::from_rgb(255, 100, 100)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mode_label = if self.config.virtual_mic_mode {
                        "Mode: Virtual Mic"
                    } else {
                        "Mode: Zero-Driver"
                    };
                    ui.label(egui::RichText::new(mode_label).weak());
                });
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(8.0);

            let update_info = self.update.lock().ok().and_then(|guard| guard.clone());
            if let Some(info) = update_info {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 180, 80),
                        format!(
                            "Update available: v{} (you have v{})",
                            info.version,
                            updater::CURRENT_VERSION
                        ),
                    );
                    if ui.button("Download").clicked() {
                        let _ = std::process::Command::new("cmd")
                            .args(["/C", "start", "", &info.release_url])
                            .spawn();
                    }
                });
                ui.add_space(10.0);
            }

            egui::ScrollArea::vertical().show(ui, |ui| {
                // Primary Controls
                ui.label("Gemini API Key:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.config.gemini_api_key)
                        .password(true)
                        .hint_text("Enter your Gemini API key")
                        .desired_width(f32::INFINITY),
                );

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("My Language:");
                    ui.add(egui::TextEdit::singleline(&mut self.config.my_language).desired_width(80.0));
                    ui.add_space(16.0);
                    ui.label("Target Language:");
                    ui.add(egui::TextEdit::singleline(&mut self.config.target_language).desired_width(80.0));
                });

                ui.add_space(10.0);
                ui.add_enabled_ui(!self.is_running, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Direction");
                        ui.selectable_value(&mut self.config.direction, Direction::TwoWay, "Two-way");
                        ui.selectable_value(&mut self.config.direction, Direction::TargetToUser, "Target \u{2192} User");
                        ui.selectable_value(&mut self.config.direction, Direction::UserToTarget, "User \u{2192} Target");
                    });
                });
                let route=match self.config.direction {
                    Direction::TwoWay=>"System audio and microphone",
                    Direction::TargetToUser=>"System audio only. Microphone off.",
                    Direction::UserToTarget=>"Microphone only. System capture off.",
                };
                ui.small(route);
                if self.config.direction.mic() {
                    if self.config.virtual_mic_mode {
                        ui.small("My translation goes to the virtual mic.");
                    } else {
                        ui.add_enabled(!self.is_running,egui::Checkbox::new(&mut self.config.hear_translation,"Hear my translation on speakers / headphones"));
                        if self.config.hear_translation && !self.config.echo_protection {ui.small("Use headphones to avoid microphone feedback.");}
                    }
                }
                if self.config.direction.mic() {
                    ui.add_enabled(!self.is_running,egui::Checkbox::new(&mut self.config.echo_protection, "Echo protection (pause mic during translation playback)"));
                    if self.config.echo_protection && self.config.virtual_mic_mode {
                        ui.small("Wait for Ready after playback. Immediate repeats may be skipped.");
                    }
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if self.is_running {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    egui::RichText::new("STOP TRANSLATION")
                                        .size(15.0)
                                        .color(egui::Color32::WHITE),
                                ),
                            )
                            .clicked()
                        {
                            self.stop_translation();
                        }
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new(self.connection_label())
                                .color(if self.config.direction.ready(self.ready) {egui::Color32::GREEN} else {egui::Color32::YELLOW})
                                .strong(),
                        );
                    } else {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    egui::RichText::new("START TRANSLATION")
                                        .size(15.0)
                                        .color(egui::Color32::WHITE),
                                ),
                            )
                            .clicked()
                        {
                            self.start_translation();
                        }
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new("Status: STOPPED")
                                .color(egui::Color32::RED)
                                .strong(),
                        );
                    }
                });

                if let Some(ref status) = self.status_message {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(status).small());
                }

                let resolved_mic = if self.config.direction.mic(){ self
                    .config
                    .mic_device
                    .as_deref()
                    .or(self.auto_mic_name.as_deref())
                    .unwrap_or("None detected")} else {"Off"};
                let resolved_spk = self
                    .config
                    .output_device
                    .as_deref()
                    .or(self.auto_output_name.as_deref())
                    .unwrap_or("None detected");
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "Auto Audio -> Mic: {} | Speakers: {}",
                        resolved_mic, resolved_spk
                    ))
                    .small()
                    .weak(),
                );
                ui.label(
                    egui::RichText::new(format!("Logs: {}", logger::log_paths_display()))
                        .small()
                        .weak(),
                );

                // Live Captions Panel
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Live Captions").strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Clear").clicked() {
                            self.captions.clear();
                        }
                    });
                });

                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_min_height(150.0);
                    egui::ScrollArea::vertical()
                        .id_source("captions_scroll")
                        .max_height(180.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            if self.captions.is_empty() {
                                ui.label(
                                    egui::RichText::new(
                                        "Live captions for the selected direction will appear here.",
                                    )
                                    .weak()
                                    .italics(),
                                );
                            } else {
                                for (tag, text, color) in &self.captions {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(egui::RichText::new(tag).monospace().color(*color));
                                        ui.label(text);
                                    });
                                }
                            }
                        });
                });

                // Settings Section
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let toggle_text = if self.show_settings {
                        "▼ Settings & Audio Routing"
                    } else {
                        "▶ Settings & Audio Routing"
                    };
                    if ui.button(toggle_text).clicked() {
                        self.show_settings = !self.show_settings;
                    }
                    if ui.button("Save Settings").clicked() {
                        match self.config.save() {
                            Ok(()) => self.status_message = Some("Settings saved.".to_string()),
                            Err(e) => self.status_message = Some(format!("⚠️ Save failed: {}", e)),
                        }
                    }
                });

                if self.show_settings {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("Audio Devices (Auto-Selects Physical Mic & Speakers)").strong());
                    if ui.button("Refresh Devices").clicked() {
                        let (i, o, v) = Self::refresh_devices();
                        self.input_devices = i;
                        self.output_devices = o;
                        self.virtual_output_devices = v;
                        self.auto_mic_name = audio::devices::resolved_default_physical_input_name();
                        self.auto_output_name = audio::devices::resolved_default_physical_output_name();
                        self.driver_state = virtual_driver_manager::inspect_virtual_driver();
                    }

                    ui.horizontal(|ui| {
                        ui.label("My Microphone:");
                        let mut current_mic = self
                            .config
                            .mic_device
                            .clone()
                            .unwrap_or_else(|| "Default".to_string());
                        egui::ComboBox::from_id_source("mic")
                            .selected_text(&current_mic)
                            .show_ui(ui, |ui| {
                                for dev in &self.input_devices {
                                    ui.selectable_value(&mut current_mic, dev.clone(), dev);
                                }
                            });
                        self.config.mic_device = if current_mic == "Default" {
                            None
                        } else {
                            Some(current_mic)
                        };
                    });

                    ui.add_enabled_ui(!self.is_running && self.config.direction.mic(), |ui|{
                        ui.add(egui::Slider::new(&mut self.config.mic_threshold,0..=800).text("Mic noise threshold"));
                        ui.small("Raise for false captions. Lower for soft speech. 0 disables filtering.");
                    });
                    ui.horizontal(|ui| {
                        ui.label("System Audio (WASAPI Loopback):");
                        let mut current_sys = self
                            .config
                            .system_audio_device
                            .clone()
                            .unwrap_or_else(|| "Default".to_string());
                        egui::ComboBox::from_id_source("sys")
                            .selected_text(&current_sys)
                            .show_ui(ui, |ui| {
                                for dev in &self.output_devices {
                                    ui.selectable_value(&mut current_sys, dev.clone(), dev);
                                }
                            });
                        self.config.system_audio_device = if current_sys == "Default" {
                            None
                        } else {
                            Some(current_sys)
                        };
                    });

                    ui.horizontal(|ui| {
                        ui.label("Speakers / headphones:");
                        let mut current_out = self
                            .config
                            .output_device
                            .clone()
                            .unwrap_or_else(|| "Default".to_string());
                        egui::ComboBox::from_id_source("out")
                            .selected_text(&current_out)
                            .show_ui(ui, |ui| {
                                for dev in &self.output_devices {
                                    ui.selectable_value(&mut current_out, dev.clone(), dev);
                                }
                            });
                        self.config.output_device = if current_out == "Default" {
                            None
                        } else {
                            Some(current_out)
                        };
                    });

                    // Optional Virtual Mic Mode
                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Optional: Virtual Mic Mode (Discord / Meet / Games)").strong());
                    ui.add_enabled(!self.is_running, egui::Checkbox::new(
                        &mut self.config.virtual_mic_mode,
                        "Send my translation to a virtual mic instead of speakers",
                    ));

                    ui.label(egui::RichText::new(self.driver_state.summary_message()).small());

                    ui.horizontal(|ui| {
                        if ui.button("Refresh Driver Status").clicked() {
                            self.driver_state = virtual_driver_manager::inspect_virtual_driver();
                        }
                        if !self.driver_state.is_installed()
                            && ui.button("Install Virtual Mic Driver").clicked()
                        {
                            match virtual_driver_manager::install_virtual_mic_driver() {
                                Ok(msg) => self.status_message = Some(msg),
                                Err(e) => self.status_message = Some(format!("⚠️ {}", e)),
                            }
                            self.driver_state = virtual_driver_manager::inspect_virtual_driver();
                        }
                    });

                    if self.config.virtual_mic_mode {
                        ui.horizontal(|ui| {
                            ui.label("Virtual Mic Output:");
                            let mut current_virt = self
                                .config
                                .virtual_mic_device
                                .clone()
                                .unwrap_or_else(|| "Auto".to_string());
                            egui::ComboBox::from_id_source("virt")
                                .selected_text(&current_virt)
                                .show_ui(ui, |ui| {
                                    for dev in &self.virtual_output_devices {
                                        ui.selectable_value(&mut current_virt, dev.clone(), dev);
                                    }
                                });
                            self.config.virtual_mic_device = if current_virt == "Auto" {
                                None
                            } else {
                                Some(current_virt)
                            };
                        });
                    }

                    // Prompts
                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Incoming Prompt (What you hear):")
                            .color(egui::Color32::from_rgb(255, 150, 150)),
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut self.config.incoming_prompt)
                            .desired_width(f32::INFINITY)
                            .desired_rows(4),
                    );

                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("Outgoing Prompt (What they hear / Live Caption):")
                            .color(egui::Color32::from_rgb(255, 150, 150)),
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut self.config.outgoing_prompt)
                            .desired_width(f32::INFINITY)
                            .desired_rows(4),
                    );
                }
            });
        });
    }
}

fn run_translation_session(
    config: Config,
    rt: Arc<Runtime>,
    stop_rx: tokio::sync::oneshot::Receiver<()>,
    ui_tx: mpsc::UnboundedSender<UiEvent>,
) -> Result<()> {
    logger::log_line(
        "SYS",
        &format!(
            "Starting translation (direction={:?}, virtual_mic_mode={}, my_lang={}, target_lang={})",
            config.direction, config.virtual_mic_mode, config.my_language, config.target_language
        ),
    );
    let (system_audio_tx, _) = tokio::sync::broadcast::channel::<Vec<i16>>(128);
    let (mic_tx, _) = tokio::sync::broadcast::channel::<Vec<i16>>(128);

    let (caption_tx, mut caption_rx) = mpsc::unbounded_channel::<CaptionEvent>();
    let ui_tx_captions = ui_tx.clone();
    let caption_forwarder = rt.spawn(async move {
        while let Some(ev) = caption_rx.recv().await {
            let _ = ui_tx_captions.send(UiEvent::Caption(ev));
        }
    });

    let monitor = (config.echo_protection && config.virtual_mic_mode && config.direction.system())
        .then(audio::monitor::Monitor::default);
    // 1. Native Windows WASAPI Loopback capture for incoming system audio
    #[cfg(windows)]
    let _loopback_handle = if !config.direction.system() {
        None
    } else {
        match audio::wasapi_loopback::start_wasapi_loopback(
            system_audio_tx.clone(),
            config.system_audio_device.clone(),
            monitor.clone(),
        ) {
            Ok(handle) => Some(handle),
            Err(e) => {
                let _ = ui_tx.send(UiEvent::Status(format!(
                    "⚠️ System loopback unavailable: {}",
                    e
                )));
                None
            }
        }
    };

    #[cfg(windows)]
    let has_loopback = _loopback_handle.is_some();
    #[cfg(not(windows))]
    let has_loopback = false;
    // 2. Speaker playback for the incoming direction
    let (_incoming_output_stream, incoming_playback) = if !has_loopback {
        (None, None)
    } else {
        match audio::output::start_audio_output_with_device(config.output_device.as_deref()) {
            Ok((stream, handle)) => (Some(stream), Some(handle)),
            Err(e) => {
                let _ = ui_tx.send(UiEvent::Status(format!(
                    "⚠️ Speaker playback unavailable (captions still active): {}",
                    e
                )));
                (None, None)
            }
        }
    };

    if let (Some(handle), Some(monitor)) = (&incoming_playback, monitor) {
        handle.monitor(monitor);
    }

    // 3. Default microphone capture
    let _mic_stream = if !config.direction.mic() {
        None
    } else {
        match audio::input::start_audio_input_with_device(
            mic_tx.clone(),
            config.mic_device.as_deref(),
            config.mic_threshold,
            config.echo_protection,
        ) {
            Ok(stream) => Some(stream),
            Err(e) => {
                let _ = ui_tx.send(UiEvent::Status(format!("⚠️ Microphone unavailable: {}", e)));
                None
            }
        }
    };

    let has_mic = _mic_stream.is_some();
    anyhow::ensure!(has_loopback || has_mic, "No audio capture available");
    // Separate streams keep interruptions and queue flushes local to each direction.
    let output = if has_mic {
        config.mic_output()
    } else {
        MicOutput::Off
    };
    // A fresh reference pair per Start, retained across network reconnects only.
    let echo = (config.echo_protection && has_mic).then(audio::echo::EchoReferences::default);
    let outgoing = match output {
        MicOutput::Speakers => Some(audio::output::start_audio_output_with_device(
            config.output_device.as_deref(),
        )),
        MicOutput::VirtualMic => Some(audio::virtual_output::start_virtual_output(
            config.virtual_mic_device.as_deref(),
            echo.as_ref().map(|r| r.virtual_output.clone()),
        )),
        MicOutput::Off | MicOutput::Captions => None,
    };
    let (_outgoing_stream, outgoing_playback) = match outgoing {
        Some(Ok((stream, handle))) => (Some(stream), Some(handle)),
        Some(Err(e)) => {
            let _ = ui_tx.send(UiEvent::Status(format!(
                "Outgoing {output:?} unavailable ({e}). Captions only."
            )));
            (None, None)
        }
        None => (None, None),
    };
    logger::log_line(
        "AUDIO",
        &format!(
            "Mic translation route: {output:?}, playback active: {}",
            outgoing_playback.is_some()
        ),
    );

    let incoming_config = gemini::session::SessionConfig {
        protect_virtual: config.echo_protection && config.virtual_mic_mode,
        echo: echo.clone(),
        api_key: config.gemini_api_key.trim().to_owned(),
        model: config.gemini_model.clone(),
        session_type: SessionType::Incoming,
        source_language: config.target_language.clone(),
        target_language: config.my_language.clone(),
        system_instruction: config
            .incoming_prompt
            .replace("{TARGET_LANG}", &config.my_language),
    };

    let outgoing_config = gemini::session::SessionConfig {
        protect_virtual: config.echo_protection
            && output == MicOutput::VirtualMic
            && outgoing_playback.is_some(),
        echo: echo.clone(),
        api_key: config.gemini_api_key.trim().to_owned(),
        model: config.gemini_model.clone(),
        session_type: SessionType::Outgoing,
        source_language: config.my_language.clone(),
        target_language: config.target_language.clone(),
        system_instruction: config
            .outgoing_prompt
            .replace("{TARGET_LANG}", &config.target_language),
    };

    // Keep both network futures scoped to the session. Dropping the select
    // cancels reads, writes and reconnect delays before the UI can restart.
    rt.block_on(async {
        let result=tokio::select!{
            _=stop_rx=>Ok(()),
            res=run_direction(incoming_config,system_audio_tx,incoming_playback.clone(),caption_tx.clone(),ui_tx.clone()),if has_loopback=>res,
            res=run_direction(outgoing_config,mic_tx,outgoing_playback.clone(),caption_tx,ui_tx),if has_mic=>res,
        };
        caption_forwarder.abort();
        let _=caption_forwarder.await;
        result
    })?;
    for handle in [incoming_playback, outgoing_playback].into_iter().flatten() {
        handle.flush();
    }
    Ok(())
}

async fn run_direction(
    cfg: gemini::session::SessionConfig,
    audio: tokio::sync::broadcast::Sender<Vec<i16>>,
    playback: Option<audio::output::PlaybackHandle>,
    captions: mpsc::UnboundedSender<CaptionEvent>,
    ui: mpsc::UnboundedSender<UiEvent>,
) -> Result<()> {
    let mut delay = 1;
    let mut failures = 0;
    loop {
        let started = std::time::Instant::now();
        let result = gemini::session::run_gemini_session(
            cfg.clone(),
            &ui,
            audio.subscribe(),
            playback.clone(),
            captions.clone(),
        )
        .await;
        if let Some(handle) = &playback {
            // Reconnecting should not cut off already accepted translations.
            // Explicit stop still flushes both outputs above.
            if cfg.protect_virtual {
                handle.finish_turn();
            } else {
                handle.flush();
            }
        }
        if ui.send(UiEvent::Ready(cfg.session_type, false)).is_err() {
            return Ok(());
        }
        if started.elapsed().as_secs() > 60 {
            delay = 1;
            failures = 0;
        } else {
            failures += 1;
            if failures >= 6 {
                anyhow::bail!("{:?} connection failed repeatedly. Check your API key, model, quota and network, then restart translation.",cfg.session_type);
            }
        }
        logger::log_line(
            "NET",
            &format!(
                "{:?} disconnected ({:?}), retrying in {}s",
                cfg.session_type,
                result.err().map(|e| e.to_string()),
                delay
            ),
        );
        tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
        delay = (delay * 2).min(30);
    }
}
