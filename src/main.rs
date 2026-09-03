
mod audio;
mod config;
mod gemini;
mod terminal;

use anyhow::Result;
use config::Config;
use eframe::egui;
use std::sync::Arc;
use tokio::runtime::Runtime;

pub fn main() -> eframe::Result<()> {
    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed to create tokio runtime"),
    );

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([600.0, 750.0])
            .with_min_inner_size([400.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Xtranslate",
        options,
        Box::new(|cc| {
            // Set Minimal Dark Red theme
            let mut visuals = egui::Visuals::dark();
            visuals.selection.bg_fill = egui::Color32::from_rgb(180, 40, 40);
            visuals.hyperlink_color = egui::Color32::from_rgb(255, 80, 80);
            visuals.window_fill = egui::Color32::from_rgb(20, 15, 15);
            visuals.panel_fill = egui::Color32::from_rgb(20, 15, 15);
            
            // Adjust widgets to have red borders/tones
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
    stop_tx: Option<tokio::sync::oneshot::Sender<()>>,
    input_devices: Vec<String>,
    output_devices: Vec<String>,
}

impl LiveTransApp {
    fn new(rt: Arc<Runtime>) -> Self {
        let config = Config::load().unwrap_or_default();
        let (input_devices, output_devices) = Self::refresh_devices();
        Self {
            config,
            rt,
            is_running: false,
            stop_tx: None,
            input_devices,
            output_devices,
        }
    }

    fn refresh_devices() -> (Vec<String>, Vec<String>) {
        use cpal::traits::{DeviceTrait, HostTrait};
        let host = cpal::default_host();
        let mut inputs = vec!["Default".to_string()];
        let mut outputs = vec!["Default".to_string()];
        
        if let Ok(devices) = host.input_devices() {
            for device in devices {
                if let Ok(name) = device.name() { inputs.push(name); }
            }
        }
        if let Ok(devices) = host.output_devices() {
            for device in devices {
                if let Ok(name) = device.name() { outputs.push(name); }
            }
        }
        (inputs, outputs)
    }

    fn start_translation(&mut self) {
        if self.is_running {
            return;
        }
        
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.stop_tx = Some(tx);
        self.is_running = true;

        let config_clone = self.config.clone();
        let rt_clone = self.rt.clone();

        std::thread::spawn(move || {
            let _guard = rt_clone.enter();
            if let Err(e) = run_full_mode_sync(config_clone, rt_clone, rx) {
                eprintln!("Error running translation: {}", e);
            }
        });
    }

    fn stop_translation(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        self.is_running = false;
    }
}

impl eframe::App for LiveTransApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.heading(egui::RichText::new("Xtranslate").size(24.0).color(egui::Color32::from_rgb(255, 100, 100)));
            });
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label("Gemini API Key:");
                ui.add(egui::TextEdit::singleline(&mut self.config.gemini_api_key).password(true).desired_width(f32::INFINITY));

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label("My Language:");
                    ui.text_edit_singleline(&mut self.config.my_language);
                    ui.add_space(20.0);
                    ui.label("Target Language:");
                    ui.text_edit_singleline(&mut self.config.target_language);
                });

                ui.add_space(20.0);
                ui.label(egui::RichText::new("Incoming Prompt (What you hear):").color(egui::Color32::from_rgb(255, 150, 150)));
                ui.add(egui::TextEdit::multiline(&mut self.config.incoming_prompt).desired_width(f32::INFINITY).desired_rows(5));

                ui.add_space(10.0);
                ui.label(egui::RichText::new("Outgoing Prompt (What they hear):").color(egui::Color32::from_rgb(255, 150, 150)));
                ui.add(egui::TextEdit::multiline(&mut self.config.outgoing_prompt).desired_width(f32::INFINITY).desired_rows(5));

                ui.add_space(20.0);
                ui.separator();
                ui.add_space(10.0);
                
                ui.label(egui::RichText::new("Audio Devices").strong());
                if ui.button("Refresh Devices").clicked() {
                    let (i, o) = Self::refresh_devices();
                    self.input_devices = i;
                    self.output_devices = o;
                }

                ui.horizontal(|ui| {
                    ui.label("My Microphone:");
                    let mut current_mic = self.config.mic_device.clone().unwrap_or_else(|| "Default".to_string());
                    egui::ComboBox::from_id_source("mic").selected_text(&current_mic).show_ui(ui, |ui| {
                        for dev in &self.input_devices {
                            ui.selectable_value(&mut current_mic, dev.clone(), dev);
                        }
                    });
                    self.config.mic_device = if current_mic == "Default" { None } else { Some(current_mic) };
                });

                ui.horizontal(|ui| {
                    ui.label("System Audio (Target's Voice):");
                    let mut current_sys = self.config.system_audio_device.clone().unwrap_or_else(|| "Default".to_string());
                    egui::ComboBox::from_id_source("sys").selected_text(&current_sys).show_ui(ui, |ui| {
                        for dev in &self.output_devices {
                            ui.selectable_value(&mut current_sys, dev.clone(), dev);
                        }
                    });
                    self.config.system_audio_device = if current_sys == "Default" { None } else { Some(current_sys) };
                });

                ui.horizontal(|ui| {
                    ui.label("My Speakers (Translation Playback):");
                    let mut current_out = self.config.output_device.clone().unwrap_or_else(|| "Default".to_string());
                    egui::ComboBox::from_id_source("out").selected_text(&current_out).show_ui(ui, |ui| {
                        for dev in &self.output_devices {
                            ui.selectable_value(&mut current_out, dev.clone(), dev);
                        }
                    });
                    self.config.output_device = if current_out == "Default" { None } else { Some(current_out) };
                });

                ui.add_space(20.0);
                
                ui.horizontal(|ui| {
                    if ui.button("Save Settings").clicked() {
                        if let Err(e) = self.config.save() {
                            eprintln!("Failed to save config: {}", e);
                        }
                    }
                });

                ui.add_space(20.0);
                ui.separator();
                ui.add_space(20.0);

                ui.vertical_centered(|ui| {
                    if self.is_running {
                        if ui.add_sized([200.0, 40.0], egui::Button::new(egui::RichText::new("STOP TRANSLATION").size(16.0).color(egui::Color32::WHITE))).clicked() {
                            self.stop_translation();
                        }
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new("Status: RUNNING").color(egui::Color32::GREEN).strong().size(16.0));
                    } else {
                        if ui.add_sized([200.0, 40.0], egui::Button::new(egui::RichText::new("START TRANSLATION").size(16.0).color(egui::Color32::WHITE))).clicked() {
                            let _ = self.config.save();
                            self.start_translation();
                        }
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new("Status: STOPPED").color(egui::Color32::RED).strong().size(16.0));
                    }
                });
            });
        });
    }
}

fn run_full_mode_sync(
    config: Config,
    rt: Arc<Runtime>,
    stop_rx: tokio::sync::oneshot::Receiver<()>
) -> Result<()> {
    // Setup channels
    let (system_audio_tx, _) = tokio::sync::broadcast::channel::<Vec<i16>>(2048);
    let (mic_tx, _) = tokio::sync::broadcast::channel::<Vec<i16>>(2048);

    // Initialize incoming translation path
    #[cfg(windows)]
    {
        let _ = audio::wasapi_loopback::start_wasapi_loopback(
            system_audio_tx.clone(),
            config.system_audio_device.clone(),
        );
    }

    let (_incoming_output_stream, incoming_audio_tx) = match audio::output::start_audio_output_with_device(config.output_device.as_deref()) {
        Ok(result) => (Some(result.0), result.1),
        Err(e) => {
            eprintln!("Warning: Output device failed: {}", e);
            let (tx, _) = tokio::sync::mpsc::unbounded_channel();
            (None, tx)
        }
    };

    let mic_device_name = config.mic_device.as_deref();
    let _mic_stream = match audio::input::start_audio_input_with_device(mic_tx.clone(), mic_device_name) {
        Ok(stream) => Some(stream),
        Err(e) => {
            eprintln!("Warning: Mic device failed: {}", e);
            None
        }
    };

    let virtual_device = config
        .virtual_device
        .clone()
        .unwrap_or_else(|| "VB-Audio".to_string());

    let (_virtual_output_stream, outgoing_audio_tx, _virtual_stats) =
        match audio::virtual_output::start_virtual_output(&virtual_device) {
            Ok(result) => result,
            Err(_) => {
                let fallback_stats = std::sync::Arc::new(std::sync::Mutex::new(
                    audio::virtual_output::AudioStats::default()
                ));
                match audio::output::start_audio_output_with_device(config.output_device.as_deref()) {
                    Ok((stream, tx)) => (stream, tx, fallback_stats),
                    Err(e2) => return Err(e2),
                }
            }
        };

    let incoming_config = gemini::session::SessionConfig {
        api_key: config.gemini_api_key.clone(),
        model: config.gemini_model.clone(),
        session_type: gemini::session::SessionType::Incoming,
        source_language: "auto".to_string(),
        target_language: config.my_language.clone(),
        system_instruction: config.incoming_prompt.replace("{TARGET_LANG}", &config.my_language),
    };

    let outgoing_config = gemini::session::SessionConfig {
        api_key: config.gemini_api_key.clone(),
        model: config.gemini_model.clone(),
        session_type: gemini::session::SessionType::Outgoing,
        source_language: "auto".to_string(),
        target_language: config.target_language.clone(),
        system_instruction: config.outgoing_prompt.replace("{TARGET_LANG}", &config.target_language),
    };

    let incoming_task = rt.spawn({
        let incoming_config = incoming_config.clone();
        let incoming_audio_tx = incoming_audio_tx.clone();
        let system_audio_tx = system_audio_tx.clone();

        async move {
            loop {
                let audio_rx = system_audio_tx.subscribe();
                let _ = gemini::session::run_gemini_session(
                    incoming_config.clone(),
                    audio_rx,
                    incoming_audio_tx.clone(),
                ).await;
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
        }
    });

    let outgoing_task = rt.spawn({
        let outgoing_config = outgoing_config.clone();
        let outgoing_audio_tx = outgoing_audio_tx.clone();
        let mic_tx = mic_tx.clone();

        async move {
            loop {
                let audio_rx = mic_tx.subscribe();
                let _ = gemini::session::run_gemini_session(
                    outgoing_config.clone(),
                    audio_rx,
                    outgoing_audio_tx.clone(),
                ).await;
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
        }
    });

    // Wait until stop signal received
    rt.block_on(async move {
        let _ = stop_rx.await;
    });
    
    incoming_task.abort();
    outgoing_task.abort();
    
    Ok(())
}
