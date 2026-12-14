use self::SettingsTab::*;
use super::{gemini::models, logger, LiveTransApp};
use eframe::egui;
use tokio::sync::oneshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum SettingsTab {
    Voices,
    Audio,
    Api,
    Captions,
    More,
}

use crate::preview::VOICES;
enum PreviewAction {
    Play(&'static str),
    Stop,
}

fn voice_picker(
    ui: &mut egui::Ui,
    label: &str,
    hint: &str,
    voice: &mut Option<String>,
    active: bool,
    automatic: bool,
) -> Option<PreviewAction> {
    let mut action = None;
    egui::Frame::group(ui.style())
        .inner_margin(12.)
        .fill(egui::Color32::from_rgb(32, 24, 25))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(label).strong().size(16.));
            ui.label(hint);
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_source(label)
                    .width(212.)
                    .height(235.)
                    .selected_text(voice.as_deref().unwrap_or("Model default"))
                    .show_ui(ui, |ui| {
                        if ui.selectable_value(voice, None, "Model default").clicked() {
                            action = Some(PreviewAction::Stop);
                        }
                        for &name in VOICES {
                            if ui
                                .selectable_label(voice.as_deref() == Some(name), name)
                                .clicked()
                            {
                                *voice = Some(name.into());
                                action = Some(if automatic {
                                    PreviewAction::Play(name)
                                } else {
                                    PreviewAction::Stop
                                });
                            }
                        }
                    });
                let selected = VOICES
                    .iter()
                    .copied()
                    .find(|v| Some(*v) == voice.as_deref());
                let button = egui::Button::new(if active { "Stop" } else { "Preview" });
                if ui
                    .add_enabled(selected.is_some(), button)
                    .on_disabled_hover_text("Choose a named preset. The model default can change.")
                    .clicked()
                {
                    action = if active {
                        Some(PreviewAction::Stop)
                    } else {
                        selected.map(PreviewAction::Play)
                    };
                }
            });
        });
    action
}

#[derive(Default)]
pub(super) struct ModelPicker {
    discovered: Option<Vec<String>>,
    pending: Option<oneshot::Receiver<Result<Vec<String>, String>>>,
    custom: [bool; 3],
    status: String,
}

impl ModelPicker {
    fn refresh(&mut self, rt: &tokio::runtime::Runtime, key: String) {
        let (tx, rx) = oneshot::channel();
        self.pending = Some(rx);
        self.status = "Checking Google for Live audio models...".into();
        rt.spawn(async move {
            let operation=tokio::task::spawn_blocking(move ||models::discover(&key));
            let result=match tokio::time::timeout(std::time::Duration::from_secs(16),operation).await {
                Ok(Ok(Ok(ids))) if !ids.is_empty()=>Ok(ids),
                Ok(Ok(Ok(_)))=>Err("Google listed no compatible Live audio models for this key.".into()),
                _=>Err("Could not refresh. Check your connection and API key. Your selections are unchanged.".into()),
            };
            let _=tx.send(result);
        });
    }

    fn poll(&mut self, ui: &egui::Ui) {
        let Some(rx) = &mut self.pending else { return };
        match rx.try_recv() {
            Ok(Ok(ids)) => {
                self.status = format!(
                    "Google listed {} Live audio candidates. Access and quota can vary.",
                    ids.len()
                );
                self.discovered = Some(ids);
            }
            Ok(Err(message)) => self.status = message,
            Err(oneshot::error::TryRecvError::Empty) => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(_) => self.status = "Check cancelled.".into(),
        }
        self.pending = None;
    }

    fn pick(&mut self, ui: &mut egui::Ui, index: usize, heading: &str, id: &mut String) {
        ui.strong(heading);
        let inherit = index != 0;
        let canonical = models::canonical(id);
        let current = if inherit && id.trim().is_empty() && !self.custom[index] {
            "Use shared model"
        } else if self.custom[index] || id.trim().is_empty() {
            "Custom ID"
        } else {
            models::label(&canonical)
        };
        let choices: Vec<&str> = match &self.discovered {
            Some(ids) => ids.iter().map(String::as_str).collect(),
            None => models::PRESETS.iter().map(|(id, _)| *id).collect(),
        };
        let mut custom =
            self.custom[index] || (!id.trim().is_empty() && !choices.contains(&canonical.as_str()));
        egui::ComboBox::from_id_source(("model", index))
            .width(ui.available_width().min(378.))
            .height(294.)
            .selected_text(if custom { "Custom ID" } else { current })
            .show_ui(ui, |ui| {
                if inherit
                    && ui
                        .selectable_label(id.is_empty() && !custom, "Use shared model")
                        .clicked()
                {
                    id.clear();
                    custom = false;
                }
                for &option in &choices {
                    if ui
                        .selectable_label(!custom && canonical == option, models::label(option))
                        .on_hover_text(option)
                        .clicked()
                    {
                        *id = option.into();
                        custom = false;
                    }
                }
                if ui.selectable_label(custom, "Custom ID").clicked() {
                    custom = true;
                }
            });
        self.custom[index] = custom;
        if custom {
            ui.add(
                egui::TextEdit::singleline(id)
                    .hint_text("Enter a Gemini Live audio model ID")
                    .desired_width(f32::INFINITY),
            );
        }
    }
}

impl LiveTransApp {
    pub(super) fn draw_settings(&mut self, ui: &mut egui::Ui, tab: SettingsTab) {
        ui.spacing_mut().button_padding.x = 10.;
        ui.horizontal(|ui| {
            if ui
                .button("Back")
                .on_hover_text("Keep edits in memory until Save or Start")
                .clicked()
            {
                self.settings = None;
            }
            ui.heading("Settings");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_sized(
                        [115., 30.],
                        egui::Button::new(
                            egui::RichText::new("Save settings").color(egui::Color32::WHITE),
                        )
                        .fill(egui::Color32::from_rgb(173, 43, 50)),
                    )
                    .clicked()
                {
                    self.config.popup = self.panel.lock().unwrap().prefs.clone();
                    match self
                        .config
                        .validate_models()
                        .and_then(|_| self.config.save())
                    {
                        Ok(()) => {
                            self.status_message = Some("Settings saved.".into());
                            self.settings = None;
                        }
                        Err(err) => self.status_message = Some(format!("Save failed. {err}")),
                    }
                }
            });
        });
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            for (page, label) in [
                (Voices, "Voices"),
                (Audio, "Audio"),
                (Api, "API"),
                (Captions, "Captions"),
                (More, "More"),
            ] {
                if ui.selectable_label(tab == page, label).clicked() {
                    self.settings = Some(page);
                }
            }
        });
        ui.separator();
        if let Some(message) = self
            .status_message
            .as_deref()
            .filter(|s| *s != "Settings saved.")
        {
            ui.label(message);
        }
        ui.add_space(6.);
        egui::ScrollArea::vertical()
            .id_source(("settings", tab))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.settings_content(ui, tab);
            });
    }

    fn settings_content(&mut self, ui: &mut egui::Ui, tab: SettingsTab) {
        match tab {
            Voices => {
                let incoming = self.config.model_id(&self.config.incoming_model);
                let outgoing = self.config.model_id(&self.config.outgoing_model);
                self.preview.poll(ui.ctx());
                ui.checkbox(
                    &mut self.config.preview_on_select,
                    "Play a sample when I select a voice",
                );
                ui.label("Google voice samples play on your local speakers or headphones. No API key needed.");
                ui.add_space(4.);
                for (is_incoming, title, model, voice) in [
                    (
                        true,
                        "Target to User   /   What I hear",
                        incoming,
                        &mut self.config.incoming_voice,
                    ),
                    (
                        false,
                        "User to Target   /   What they hear",
                        outgoing,
                        &mut self.config.outgoing_voice,
                    ),
                ] {
                    if models::is_legacy_translate(&model) {
                        ui.strong(title);
                        ui.label("3.5 Live Translate uses automatic voice matching. Your preset is saved for other models.");
                    } else {
                        if let Some(action) = voice_picker(
                            ui,
                            title,
                            models::label(&model),
                            voice,
                            self.preview.active(is_incoming),
                            self.config.preview_on_select,
                        ) {
                            match action {
                                PreviewAction::Play(name) => self.preview.play(
                                    &self.rt,
                                    is_incoming,
                                    name,
                                    self.config.output_device.clone(),
                                ),
                                PreviewAction::Stop => self.preview.stop(),
                            }
                            ui.ctx().request_repaint();
                        }
                    }
                    ui.add_space(10.);
                }
                ui.add_space(10.);
                if !self.preview.status.is_empty() {
                    ui.strong(&self.preview.status);
                }
                ui.label("Choose a named voice to preview it. Model default has no fixed sample.");
                ui.label("Voice availability depends on your Gemini Live model.");
                if ui.link("Change models in API settings").clicked() {
                    self.settings = Some(Api);
                }
            }
            Audio => {
                ui.strong("Outgoing audio");
                self.draw_routing(ui);
                ui.separator();
                self.draw_devices(ui);
            }
            Api => self.draw_api(ui),
            Captions => {
                ui.strong("Floating captions");
                {
                    let mut panel = self.panel.lock().unwrap();
                    ui.checkbox(&mut panel.prefs.always_on_top, "Keep pop-up on top");
                    ui.checkbox(&mut panel.prefs.clear_bg, "Transparent pop-up background");
                    ui.add(
                        egui::Slider::new(&mut panel.prefs.opacity, 0.20..=1.)
                            .text("Pop-up opacity"),
                    );
                }
            }
            More => {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Demo preview").clicked() {
                        self.settings = None;
                        self.start_demo_preview();
                    }
                    if ui.button("Quick tour").clicked() {
                        self.settings = None;
                        self.tour_step = 0;
                        self.show_tour = true;
                    }
                });
                ui.add_space(12.);
                ui.strong("Translation prompts");
                ui.label("Use {TARGET_LANG} for the translation language.");
                ui.label(
                    egui::RichText::new("Incoming instructions")
                        .color(egui::Color32::from_rgb(255, 150, 150)),
                );
                ui.add(
                    egui::TextEdit::multiline(&mut self.config.incoming_prompt)
                        .desired_width(f32::INFINITY)
                        .desired_rows(4),
                );

                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("Outgoing instructions")
                        .color(egui::Color32::from_rgb(255, 150, 150)),
                );
                ui.add(
                    egui::TextEdit::multiline(&mut self.config.outgoing_prompt)
                        .desired_width(f32::INFINITY)
                        .desired_rows(4),
                );
                ui.separator();
                ui.strong("Diagnostics");
                let resolved_mic = if self.config.direction.mic() {
                    self.config
                        .mic_device
                        .as_deref()
                        .or(self.auto_mic_name.as_deref())
                        .unwrap_or("None detected")
                } else {
                    "Off"
                };
                let resolved_spk = self
                    .config
                    .output_device
                    .as_deref()
                    .or(self.auto_output_name.as_deref())
                    .unwrap_or("None detected");
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "Mic   {}     /     Playback   {}",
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
            }
        }
    }

    fn draw_api(&mut self, ui: &mut egui::Ui) {
        ui.label("Gemini API key");
        if ui
            .add(
                egui::TextEdit::singleline(&mut self.config.gemini_api_key)
                    .password(true)
                    .hint_text("Enter your Gemini API key")
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            self.models = Default::default();
        }
        self.models.poll(ui);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.models.pending.is_none() && !self.config.gemini_api_key.trim().is_empty(),
                    egui::Button::new("Refresh models"),
                )
                .on_hover_text("Ask Google for Live models using this key. No audio is sent.")
                .clicked()
            {
                self.models
                    .refresh(&self.rt, self.config.gemini_api_key.clone());
                ui.ctx().request_repaint();
            }
            ui.hyperlink_to("Get a Gemini API key", "https://aistudio.google.com/apikey");
        });
        if self.models.status.is_empty() {
            ui.label("Showing built-in presets. Refresh to list models for this key.");
        } else {
            ui.label(&self.models.status);
        }
        ui.separator();
        self.models.pick(
            ui,
            0,
            "Shared Gemini Live model",
            &mut self.config.gemini_model,
        );
        if ui.small_button("Restore shared default").clicked() {
            self.config.gemini_model = crate::config::default_model();
            self.models.custom[0] = false;
        }
        ui.add_space(6.);
        self.models.pick(
            ui,
            1,
            "Target to User   /   Incoming",
            &mut self.config.incoming_model,
        );
        ui.add_space(6.);
        self.models.pick(
            ui,
            2,
            "User to Target   /   Outgoing",
            &mut self.config.outgoing_model,
        );
        ui.separator();
        ui.label("The shared model applies unless you choose a different model for a direction.");
        for id in [&self.config.incoming_model, &self.config.outgoing_model] {
            if models::is_translate(&self.config.model_id(id)) {
                ui.label("Live Translate streams continuously. Default voice may match the speaker. 3.5 Translate uses its own voice and ignores custom prompts.");
                break;
            }
        }
    }

    fn draw_routing(&mut self, ui: &mut egui::Ui) {
        if ui
            .checkbox(
                &mut self.config.virtual_mic_mode,
                "Send my translated voice to the call via VB-CABLE",
            )
            .changed()
        {
            self.cable = Self::call_route(&self.config);
            self.route_failed = false;
        }
        if self.config.virtual_mic_mode {
            if !self.config.direction.mic() {
                ui.label("Call audio is only active in User to Target or Two-way mode.");
            } else if let Some(route) = &self.cable {
                ui.label(format!("App output: {}", route.render));
                ui.label(format!(
                    "Discord input: {}  •  Discord output: headphones",
                    route.capture
                ));
            } else {
                ui.colored_label(
                    egui::Color32::YELLOW,
                    "VB-CABLE unavailable. Outgoing captions will still work.",
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Refresh audio").clicked() {
                        self.refresh_audio();
                    }
                    ui.hyperlink_to("Get VB-CABLE", "https://vb-audio.com/Cable/");
                });
            }
        } else {
            ui.checkbox(
                &mut self.config.hear_translation,
                "Hear my translation on speakers / headphones",
            );
            if self.config.hear_translation && !self.config.echo_protection {
                ui.label("Use headphones to avoid microphone feedback.");
            }
        }
        ui.checkbox(
            &mut self.config.echo_protection,
            "Echo protection (pause mic during translation playback)",
        );
        if self.config.echo_protection && self.config.virtual_mic_mode {
            ui.label("Wait for Ready after playback. Immediate repeats may be skipped.");
        }
    }

    fn draw_devices(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Devices and system audio").strong());
        if ui.button("Refresh Audio & Processes").clicked() {
            self.refresh_audio();
        }

        ui.horizontal_wrapped(|ui| {
            ui.label("Capture from");
            let mut current_proc = self
                .config
                .target_process
                .clone()
                .unwrap_or_else(|| "All System Audio (Exclude Xtranslate)".to_string());
            egui::ComboBox::from_id_source("target_proc")
                .selected_text(&current_proc)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut current_proc,
                        "All System Audio (Exclude Xtranslate)".to_string(),
                        "All System Audio (Exclude Xtranslate)",
                    );
                    for proc_name in &self.running_processes {
                        ui.selectable_value(&mut current_proc, proc_name.clone(), proc_name);
                    }
                });
            self.config.target_process = if current_proc == "All System Audio (Exclude Xtranslate)"
            {
                None
            } else {
                Some(current_proc)
            };
        });
        ui.label("Choose Default for system audio to use process capture. A specific playback device overrides the process selection.");

        ui.horizontal_wrapped(|ui| {
            ui.label("My microphone");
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

        {
            ui.add(
                egui::Slider::new(&mut self.config.mic_threshold, 0..=800)
                    .text("Mic noise threshold"),
            );
            ui.label("Raise for false captions. Lower for soft speech. 0 disables filtering.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("System audio");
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

        ui.horizontal_wrapped(|ui| {
            ui.label("Playback");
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
    }
}

#[test]
fn settings_fit_minimum_window_and_do_not_mutate_voices() {
    let ctx = egui::Context::default();
    let cfg = crate::Config {
        tour_completed: true,
        direction: crate::Direction::TwoWay,
        incoming_voice: Some("Zubenelgenubi".into()),
        outgoing_voice: Some("Vindemiatrix".into()),
        ..Default::default()
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut app = LiveTransApp::with_config(std::sync::Arc::new(rt), cfg, None);
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(460., 620.));
    for page in [
        None,
        Some(Voices),
        Some(Audio),
        Some(Api),
        Some(Captions),
        Some(More),
    ] {
        app.settings = page;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.draw_body(ui, ctx);
                    assert!(
                        ui.min_rect().right() <= rect.right(),
                        "Overflow on {page:?}"
                    );
                });
            },
        );
        assert_eq!(app.config.incoming_voice.as_deref(), Some("Zubenelgenubi"));
        assert_eq!(app.config.outgoing_voice.as_deref(), Some("Vindemiatrix"));
    }
}
