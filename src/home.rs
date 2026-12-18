use crate::{
    design::*, languages, popup::PopupFilter, Direction, LiveTransApp, MicOutput, SettingsTab,
};
use eframe::egui::*;

impl LiveTransApp {
    pub(super) fn draw_body(&mut self, ui: &mut Ui, ctx: &Context) {
        if let Some(tab) = self.settings {
            self.draw_settings(ui, tab);
            return;
        }
        let wide = ui.available_width() >= 828.;
        ui.horizontal(|ui| {
            brand_icon(ui, &mut self.logo, 38.);
            ui.label(bold("Xtranslate", 23.));
            if wide {
                ui.add_space(5.);
                if self.is_running {
                    pill(
                        ui,
                        self.connection_label(),
                        if self.connection_label() == "Ready" {
                            MINT
                        } else {
                            ICE
                        },
                    );
                } else {
                    pill(ui, "Standby", MUTED);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.is_running && !self.config.load_failed,
                        Button::new("Settings"),
                    )
                    .on_disabled_hover_text("Stop translation or recover settings first")
                    .clicked()
                {
                    self.settings = Some(if self.config.gemini_api_key.trim().is_empty() {
                        SettingsTab::Api
                    } else {
                        SettingsTab::Voices
                    });
                }
                let mut panel = self.panel.lock().unwrap();
                if ui
                    .button(if panel.open { "Hide pop-up" } else { "Pop-up" })
                    .clicked()
                {
                    panel.open = !panel.open;
                    panel.last_applied = None;
                }
                drop(panel);
                if wide {
                    ui.menu_button("Support", |ui| {
                        ui.set_width(336.);
                        ui.with_layout(Layout::top_down(Align::Min), crate::support::details);
                    });
                }
                ui.add_enabled_ui(!self.is_running, |ui| {
                    if crate::auth::ui::draw_account_badge(&mut self.auth, ui, wide) {
                        self.clear_all();
                        self.status_message = None;
                    }
                })
                .response
                .on_disabled_hover_text("Stop translation to change accounts.");
            });
        });
        ui.add_space(if wide { 12. } else { 3. });
        let height = ui.available_height();
        if wide {
            let left = (ui.available_width() * 0.36).clamp(344., 404.);
            ui.spacing_mut().item_spacing.x = 18.;
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(left, height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_min_height(height - 40.);
                            ScrollArea::vertical()
                                .id_source("setup")
                                .max_height((height - 124.).max(100.))
                                .auto_shrink([false, false])
                                .show(ui, |ui| self.setup(ui, true));
                            self.transport(ui, ctx);
                        });
                    },
                );
                ui.allocate_ui_with_layout(
                    ui.available_size(),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        self.history(ui, height);
                    },
                );
            });
        } else {
            ScrollArea::vertical().id_source("compact").show(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.setup(ui, false);
                    self.transport(ui, ctx);
                });
                ui.add_space(4.);
                self.history(ui, (height - 490.).max(365.));
            });
        }
    }

    fn setup(&mut self, ui: &mut Ui, wide: bool) {
        ui.spacing_mut().item_spacing.y = 5.;
        ui.set_width(ui.available_width());
        ui.label(bold("Translation", 21.));
        self.recovery(ui);
        ui.add_space(6.);
        ui.add_enabled_ui(!self.is_running && !self.config.load_failed, |ui| {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 16.) / 3.;
                for (dir, title) in [
                    (Direction::TargetToUser, "Listen"),
                    (Direction::TwoWay, "Two-way"),
                    (Direction::UserToTarget, "Speak"),
                ] {
                    if segment(ui, title, dir == self.config.direction, width)
                        && self.config.direction != dir
                    {
                        self.config.direction = dir;
                        self.cable = Self::call_route(&self.config);
                        self.route_failed = false;
                    }
                }
            });
            let description = match self.config.direction {
                Direction::TargetToUser => "Target to user  /  Incoming audio only",
                Direction::TwoWay => "Incoming audio and your microphone",
                Direction::UserToTarget => "User to target  /  Microphone only",
            };
            ui.label(RichText::new(description).size(14.).color(MUTED));
            ui.add_space(7.);
            ui.label(bold("My language", 14.));
            languages::picker(ui, "my_language", &mut self.config.my_language);
            ui.spacing_mut().interact_size.y = 23.;
            ui.horizontal(|ui| {
                ui.label(bold("Target language", 14.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.link("Swap").on_hover_text("Swap languages").clicked() {
                        std::mem::swap(
                            &mut self.config.my_language,
                            &mut self.config.target_language,
                        );
                    }
                });
            });
            ui.spacing_mut().interact_size.y = 34.;
            languages::picker(ui, "target_language", &mut self.config.target_language);
        });
        ui.add_space(6.);
        ui.separator();
        ui.spacing_mut().interact_size.y = 24.;
        ui.horizontal(|ui| {
            ui.label(bold("Voices", 16.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.is_running && !self.config.load_failed,
                        Link::new("Change"),
                    )
                    .clicked()
                {
                    self.settings = Some(SettingsTab::Voices);
                }
            });
        });
        for (incoming, visible, label, color) in [
            (true, self.config.direction.system(), "Incoming", ICE),
            (false, self.config.direction.mic(), "Outgoing", MINT),
        ] {
            if visible {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(9.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4., color);
                    ui.colored_label(MUTED, label);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(bold(self.config.voice_label(incoming), 15.));
                    });
                });
            }
        }
        if !wide && self.is_running {
            ui.colored_label(ICE, self.connection_label());
        }
        if let Some(message) = &self.status_message {
            ui.label(message);
        }
        if !self.is_running {
            ui.add_space(6.);
            crate::support::early_access(ui, true);
        }
        if !wide {
            ui.add_space(3.);
            crate::support::links(ui);
        }
    }
    fn transport(&mut self, ui: &mut Ui, ctx: &Context) {
        let (route, color) = match self.config.mic_output() {
            MicOutput::Off => ("Listening on this device", MUTED),
            MicOutput::Speakers => ("Translated voice plays locally", MUTED),
            MicOutput::Captions => ("Outgoing captions only", MUTED),
            MicOutput::VbCable if self.cable.is_none() || self.route_failed => {
                ("VB-CABLE unavailable. Captions only.", ROSE)
            }
            MicOutput::VbCable => ("Call output via VB-CABLE", MUTED),
        };
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(route).size(14.).color(color));
            let needs_key = self.config.gemini_api_key.trim().is_empty();
            let label = if self.is_running {
                "Stop translation"
            } else if needs_key {
                "Set up Gemini API key"
            } else {
                "Start translation"
            };
            let button = Button::new(bold(label, 17.))
                .fill(PRIMARY)
                .rounding(10.)
                .stroke(Stroke::NONE)
                .min_size(vec2(ui.available_width(), 46.));
            if ui
                .add_enabled(
                    !self.config.load_failed && (!self.is_running || self.stop_tx.is_some()),
                    button,
                )
                .clicked()
            {
                if self.is_running {
                    self.stop_translation();
                } else if needs_key {
                    self.settings = Some(SettingsTab::Api);
                } else {
                    self.start_translation(ctx);
                }
            }
        });
    }

    fn history(&mut self, ui: &mut Ui, height: f32) {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(height - 40.);
            let empty = self.panel.lock().unwrap().captions.0.is_empty();
            ui.horizontal(|ui| {
                ui.label(bold("Live captions", 21.));
                if self.has_demo_captions {
                    pill(ui, "Demo", ICE);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(!empty, Button::new("Clear")).clicked() {
                        self.clear_all();
                    }
                });
            });
            ui.add_space(4.);
            ui.horizontal(|ui| {
                for (filter, label, width) in [
                    (PopupFilter::All, "All", 58.),
                    (PopupFilter::Incoming, "Incoming", 102.),
                    (PopupFilter::Outgoing, "Outgoing", 102.),
                ] {
                    if segment(ui, label, self.caption_filter == filter, width) {
                        self.caption_filter = filter;
                    }
                }
            });
            ui.add_space(4.);
            ui.separator();
            let available = (height - 168.).max(185.);
            let filter = self.caption_filter;
            let matches = |incoming: bool| {
                filter == PopupFilter::All || (filter == PopupFilter::Incoming) == incoming
            };
            let has_rows = self
                .panel
                .lock()
                .unwrap()
                .captions
                .0
                .iter()
                .any(|c| matches(c.is_incoming));
            if !has_rows {
                ui.add_space(((available - 185.) * 0.46).max(0.));
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(206., 68.), Sense::hover());
                    wave(ui, r.center(), ROSE, 1.);
                    ui.add_space(6.);
                    ui.label(bold(
                        if !empty {
                            "No matching captions"
                        } else if self.is_running {
                            "Listening for speech"
                        } else {
                            "Ready when you are"
                        },
                        20.,
                    ));
                    ui.colored_label(
                        MUTED,
                        if !empty {
                            "Select All to see the conversation."
                        } else if self.is_running {
                            "Captions will appear as people speak."
                        } else {
                            "Start translation or try a sample conversation."
                        },
                    );
                    if empty && !self.is_running {
                        ui.add_space(8.);
                        if ui.button("Try offline demo").clicked() {
                            self.start_demo_preview();
                        }
                    }
                });
                return;
            }
            ScrollArea::vertical()
                .id_source(("captions", filter as u8))
                .max_height(available - 32.)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mut panel = self.panel.lock().unwrap();
                    let mixed = self.has_demo_captions && panel.captions.0.iter().any(|c| !c.demo);
                    let mut rows = panel
                        .captions
                        .0
                        .iter_mut()
                        .filter(|c| matches(c.is_incoming))
                        .peekable();
                    while let Some(line) = rows.next() {
                        let (speaker, color) = if line.is_incoming {
                            ("Incoming", ICE)
                        } else if line.tag.contains("TRANS") {
                            ("Your", MINT)
                        } else {
                            ("You", MINT)
                        };
                        let translated = line.tag.contains("TRANS");
                        let pair = !translated
                            && rows.peek().is_some_and(|next| {
                                next.tag.contains("TRANS")
                                    && next.is_incoming == line.is_incoming
                                    && next.demo == line.demo
                            });
                        let bg = if line.is_incoming {
                            Color32::from_rgb(29, 42, 57)
                        } else {
                            Color32::from_rgb(25, 45, 46)
                        };
                        Frame::none()
                            .fill(bg)
                            .rounding(12.)
                            .inner_margin(Margin::symmetric(16., 12.))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let sample = if mixed && line.demo { "Demo  /  " } else { "" };
                                let suffix = if translated { " translation" } else { "" };
                                ui.label(
                                    bold(format!("{sample}{speaker}{suffix}"), 14.).color(color),
                                );
                                line.show_text(ui, false);
                                if pair {
                                    ui.add_space(1.);
                                    ui.label(bold("Translation", 13.).color(MUTED));
                                    rows.next().unwrap().show_text(ui, false);
                                }
                            });
                        ui.add_space(3.);
                    }
                });
            ui.add_space(4.);
            ui.label(
                RichText::new("Click a caption to copy it")
                    .size(13.)
                    .color(MUTED),
            );
        });
    }
}
