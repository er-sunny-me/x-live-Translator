mod popup;

use eframe::egui;
use popup::PopupSharedState;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn install_hindi_fallback_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        "C:\\Windows\\Fonts\\Nirmala.ttc",
        "C:\\Windows\\Fonts\\Nirmala.ttf",
        "C:\\Windows\\Fonts\\mangal.ttf",
        "C:\\Windows\\Fonts\\utsaah.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "hindi_fallback".to_owned(),
                egui::FontData::from_owned(bytes),
            );
            if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                list.push("hindi_fallback".to_owned());
            }
            if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                list.push("hindi_fallback".to_owned());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([660.0_f32, 820.0_f32])
            .with_min_inner_size([460.0_f32, 620.0_f32]),
        ..Default::default()
    };

    eframe::run_native(
        "Xtranslate (Pop-up Panel Test)",
        options,
        Box::new(|cc| {
            // Exact existing ("purana") Dark Red visuals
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
            install_hindi_fallback_font(&cc.egui_ctx);
            Box::new(PopupTestApp::default())
        }),
    )
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Direction {
    TwoWay,
    TargetToUser,
    UserToTarget,
}

struct PopupTestApp {
    api_key: String,
    my_language: String,
    target_language: String,
    direction: Direction,
    virtual_mic_mode: bool,
    echo_protection: bool,
    hear_translation: bool,
    show_settings: bool,
    shared: Arc<Mutex<PopupSharedState>>,
}

impl Default for PopupTestApp {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            my_language: "hi".to_string(),
            target_language: "en".to_string(),
            direction: Direction::TwoWay,
            virtual_mic_mode: false,
            echo_protection: true,
            hear_translation: false,
            show_settings: false,
            shared: Arc::new(Mutex::new(PopupSharedState::default())),
        }
    }
}

impl eframe::App for PopupTestApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (is_running, popup_open) = {
            let mut st = self.shared.lock().unwrap();
            if st.tick_demo_if_running() && st.open {
                ctx.request_repaint_of(popup::popup_viewport_id());
            }
            if st.is_running {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            (st.is_running, st.open)
        };

        // Render secondary floating Pop-up Panel (deferred viewport so it stays draggable when main UI is minimized)
        popup::show_popup_panel(ctx, &self.shared);

        // Existing ("purana") Xtranslate UI (explicitly opaque fill so main window stays solid)
        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&ctx.style()).fill(egui::Color32::from_rgb(20, 15, 15)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(
                        egui::RichText::new("Xtranslate")
                            .size(24.0_f32)
                            .color(egui::Color32::from_rgb(255, 100, 100)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let pop_btn = if popup_open {
                            "Hide Pop-up Panel"
                        } else {
                            "Open Pop-up Panel"
                        };
                        if ui.button(pop_btn).clicked() {
                            let mut st = self.shared.lock().unwrap();
                            st.open = !st.open;
                            ctx.request_repaint_of(popup::popup_viewport_id());
                        }
                        ui.add_space(8.0_f32);
                        let mode_label = if self.virtual_mic_mode {
                            "Mode: Virtual Mic"
                        } else {
                            "Mode: Zero-Driver"
                        };
                        ui.label(egui::RichText::new(mode_label).weak());
                    });
                });

                ui.add_space(6.0_f32);
                ui.separator();
                ui.add_space(8.0_f32);

                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.label("Gemini API Key:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.api_key)
                            .password(true)
                            .hint_text("Enter your Gemini API key")
                            .desired_width(f32::INFINITY),
                    );

                    ui.add_space(8.0_f32);
                    ui.horizontal(|ui| {
                        ui.label("My Language:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.my_language)
                                .desired_width(80.0_f32),
                        );
                        ui.add_space(16.0_f32);
                        ui.label("Target Language:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.target_language)
                                .desired_width(80.0_f32),
                        );
                    });

                    ui.add_space(10.0_f32);
                    ui.add_enabled_ui(!is_running, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Direction");
                            ui.selectable_value(&mut self.direction, Direction::TwoWay, "Two-way");
                            ui.selectable_value(
                                &mut self.direction,
                                Direction::TargetToUser,
                                "Target -> User",
                            );
                            ui.selectable_value(
                                &mut self.direction,
                                Direction::UserToTarget,
                                "User -> Target",
                            );
                        });
                    });

                    ui.checkbox(&mut self.echo_protection, "Echo protection");
                    ui.checkbox(&mut self.hear_translation, "Hear my translation");
                    ui.checkbox(
                        &mut self.virtual_mic_mode,
                        "Virtual Mic Mode (Route to Discord / Meet / Games)",
                    );

                    ui.add_space(12.0_f32);
                    ui.horizontal(|ui| {
                        if is_running {
                            if ui
                                .add_sized(
                                    [200.0_f32, 38.0_f32],
                                    egui::Button::new(
                                        egui::RichText::new("STOP TRANSLATION")
                                            .size(15.0_f32)
                                            .color(egui::Color32::WHITE),
                                    ),
                                )
                                .clicked()
                            {
                                self.shared.lock().unwrap().set_running(false);
                                ctx.request_repaint_of(popup::popup_viewport_id());
                            }
                            ui.add_space(10.0_f32);
                            ui.label(
                                egui::RichText::new("Ready")
                                    .color(egui::Color32::GREEN)
                                    .strong(),
                            );
                        } else {
                            if ui
                                .add_sized(
                                    [200.0_f32, 38.0_f32],
                                    egui::Button::new(
                                        egui::RichText::new("START TRANSLATION")
                                            .size(15.0_f32)
                                            .color(egui::Color32::WHITE),
                                    ),
                                )
                                .clicked()
                            {
                                self.shared.lock().unwrap().set_running(true);
                                ctx.request_repaint_of(popup::popup_viewport_id());
                            }
                            ui.add_space(10.0_f32);
                            ui.label(
                                egui::RichText::new("Status: STOPPED")
                                    .color(egui::Color32::RED)
                                    .strong(),
                            );
                        }
                    });

                    ui.add_space(12.0_f32);
                    ui.separator();
                    ui.add_space(6.0_f32);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Live Captions").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Clear").clicked() {
                                self.shared.lock().unwrap().captions.clear();
                                ctx.request_repaint_of(popup::popup_viewport_id());
                            }
                            if ui.small_button("+ Test Caption").clicked() {
                                self.shared.lock().unwrap().push_sample_caption();
                                ctx.request_repaint_of(popup::popup_viewport_id());
                            }
                        });
                    });

                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_min_height(180.0_f32);
                        let captions_snapshot = self.shared.lock().unwrap().captions.clone();
                        egui::ScrollArea::vertical()
                            .id_source("main_captions_scroll")
                            .max_height(220.0_f32)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for cap in &captions_snapshot {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            egui::RichText::new(&cap.tag)
                                                .monospace()
                                                .color(cap.color),
                                        );
                                        ui.label(&cap.text);
                                    });
                                }
                            });
                    });

                    ui.add_space(12.0_f32);
                    ui.separator();
                    if ui
                        .button(if self.show_settings {
                            "▼ Settings & Audio Routing"
                        } else {
                            "▶ Settings & Audio Routing"
                        })
                        .clicked()
                    {
                        self.show_settings = !self.show_settings;
                    }
                    if self.show_settings {
                        let mut st = self.shared.lock().unwrap();
                        let mut changed = false;
                        ui.label(egui::RichText::new("Pop-up Panel Options:").strong());
                        if ui
                            .checkbox(&mut st.always_on_top, "Pop-up Always on Top")
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .checkbox(&mut st.clear_bg, "Pop-up Clear BG (No Box)")
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut st.opacity, 0.10_f32..=0.95_f32)
                                    .text("Pop-up Opacity"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        if changed {
                            ctx.request_repaint_of(popup::popup_viewport_id());
                        }
                    }
                });
            });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn verify_hindi_font_glyphs() {
        let bytes = std::fs::read("C:\\Windows\\Fonts\\Nirmala.ttc").expect("read Nirmala.ttc");
        let mut fonts = eframe::egui::FontDefinitions::default();
        fonts.font_data.insert(
            "hindi_fallback".to_owned(),
            eframe::egui::FontData::from_owned(bytes),
        );
        fonts
            .families
            .get_mut(&eframe::egui::FontFamily::Proportional)
            .unwrap()
            .push("hindi_fallback".to_owned());

        let impls = eframe::epaint::text::Fonts::new(1.25, 4096, fonts);
        let fid = eframe::egui::FontId::proportional(14.0);
        let samples = [
            "अरे, पॉप-अप ओवरले टेस्ट करने के लिए तैयार हो?",
            "हाँ भाई, पॉप-अप स्क्रीन के ऊपर सही दिख रहा है।",
            "बहुत बढ़िया, इसे Discord या गेम विंडो के ऊपर ड्रैग कर लो!",
        ];
        for sample in samples {
            assert!(
                impls.has_glyphs(&fid, sample),
                "Missing glyph in sample: {sample}"
            );
            let galley =
                impls.layout_no_wrap(sample.to_owned(), fid.clone(), eframe::egui::Color32::WHITE);
            let non_empty_uv = galley
                .rows
                .iter()
                .flat_map(|r| r.glyphs.iter())
                .filter(|g| !g.uv_rect.is_nothing())
                .count();
            assert!(non_empty_uv > 10, "Hindi glyphs failed to rasterize!");
        }
        let img = impls.image();
        let nonzero_pixels = img.pixels.iter().filter(|&&p| p > 0.1).count();
        println!(
            "atlas={}x{} nonzero_pixels={}",
            img.size[0], img.size[1], nonzero_pixels
        );
        assert!(
            nonzero_pixels > 100,
            "Font atlas has no rendered glyph pixels!"
        );
    }
}
