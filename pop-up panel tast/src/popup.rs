use eframe::egui::{
    self, Color32, Margin, RichText, Rounding, Stroke, Vec2, ViewportBuilder, ViewportCommand,
    ViewportId, WindowLevel,
};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_CAPTIONS: usize = 200;
const POPUP_TITLE: &str = "Xtranslate Live Pop-up";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupFilter {
    All,
    Incoming,
    Outgoing,
}

#[derive(Debug, Clone)]
pub struct PopupCaption {
    pub tag: String,
    pub text: String,
    pub color: Color32,
    pub is_incoming: bool,
}

pub struct PopupSharedState {
    pub open: bool,
    pub always_on_top: bool,
    pub opacity: f32,
    pub clear_bg: bool,
    pub compact: bool,
    pub filter: PopupFilter,
    pub is_running: bool,
    pub captions: VecDeque<PopupCaption>,
    demo_idx: usize,
    last_demo_tick: Instant,
    last_applied: Option<(u8, bool)>,
}

impl Default for PopupSharedState {
    fn default() -> Self {
        let mut captions = VecDeque::new();
        captions.push_back(PopupCaption {
            tag: "[IN  HEARD]".to_string(),
            text: "Hey, ready to test the pop-up overlay?".to_string(),
            color: Color32::from_rgb(180, 210, 230),
            is_incoming: true,
        });
        captions.push_back(PopupCaption {
            tag: "[IN  TRANS]".to_string(),
            text: "अरे, पॉप-अप ओवरले टेस्ट करने के लिए तैयार हो?".to_string(),
            color: Color32::from_rgb(100, 225, 255),
            is_incoming: true,
        });

        Self {
            open: true,
            always_on_top: true,
            opacity: 0.45_f32,
            clear_bg: false,
            compact: false,
            filter: PopupFilter::All,
            is_running: false,
            captions,
            demo_idx: 0,
            last_demo_tick: Instant::now(),
            last_applied: None,
        }
    }
}

impl PopupSharedState {
    pub fn push_sample_caption(&mut self) {
        let samples = [
            (
                "[OUT YOU  ]",
                "हाँ भाई, पॉप-अप स्क्रीन के ऊपर सही दिख रहा है।",
                Color32::from_rgb(190, 225, 190),
                false,
            ),
            (
                "[OUT TRANS]",
                "Yes bro, the pop-up overlay looks clean on top of the screen.",
                Color32::from_rgb(120, 250, 140),
                false,
            ),
            (
                "[IN  HEARD]",
                "Awesome, drag it over Discord or your game window!",
                Color32::from_rgb(180, 210, 230),
                true,
            ),
            (
                "[IN  TRANS]",
                "बहुत बढ़िया, इसे Discord या गेम विंडो के ऊपर ड्रैग कर लो!",
                Color32::from_rgb(100, 225, 255),
                true,
            ),
        ];

        let (tag, text, color, is_incoming) = samples[self.demo_idx % samples.len()];
        self.demo_idx += 1;

        if self.captions.len() >= MAX_CAPTIONS {
            self.captions.pop_front();
        }
        self.captions.push_back(PopupCaption {
            tag: tag.to_string(),
            text: text.to_string(),
            color,
            is_incoming,
        });
    }

    pub fn set_running(&mut self, running: bool) {
        self.is_running = running;
        if running {
            self.last_demo_tick = Instant::now();
        }
    }

    pub fn tick_demo_if_running(&mut self) -> bool {
        if self.is_running && self.last_demo_tick.elapsed().as_secs_f32() >= 2.0_f32 {
            self.last_demo_tick = Instant::now();
            self.push_sample_caption();
            true
        } else {
            false
        }
    }
}

pub fn popup_viewport_id() -> ViewportId {
    ViewportId::from_hash_of("xtranslate_floating_popup_panel")
}

/// Renders the floating, draggable, always-on-top Pop-up Panel using a
/// deferred secondary viewport so dragging and controls keep working even
/// when the main window is minimized.
pub fn show_popup_panel(ctx: &egui::Context, shared: &Arc<Mutex<PopupSharedState>>) {
    let (open, always_on_top) = {
        let mut st = shared.lock().unwrap();
        if !st.open {
            st.last_applied = None;
            return;
        }
        (st.open, st.always_on_top)
    };
    if !open {
        return;
    }

    let viewport_id = popup_viewport_id();
    let level = if always_on_top {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    };
    let builder = ViewportBuilder::default()
        .with_title(POPUP_TITLE)
        .with_inner_size([480.0_f32, 220.0_f32])
        .with_min_inner_size([320.0_f32, 130.0_f32])
        .with_decorations(false)
        .with_visible(true)
        .with_resizable(true)
        .with_window_level(level);

    let shared_for_cb = Arc::clone(shared);
    ctx.show_viewport_deferred(viewport_id, builder, move |ui_ctx, _class| {
        if ui_ctx.input(|i| i.viewport().close_requested()) {
            let mut st = shared_for_cb.lock().unwrap();
            st.open = false;
            st.last_applied = None;
            ui_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            ui_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }

        let (alpha_byte, clear_bg, settings_changed, sync_root) = {
            let mut st = shared_for_cb.lock().unwrap();
            if !st.open {
                st.last_applied = None;
                ui_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                return;
            }

            let mut changed_data = st.tick_demo_if_running();
            if st.is_running {
                ui_ctx.request_repaint_after(Duration::from_millis(100));
            }

            let (panel_bg, header_bg, border_stroke) = if st.clear_bg {
                (
                    Color32::from_rgb(2, 2, 2),
                    Color32::from_rgb(28, 12, 16),
                    Stroke::NONE,
                )
            } else {
                (
                    Color32::from_rgb(18, 11, 13),
                    Color32::from_rgb(36, 15, 20),
                    Stroke::new(1.5_f32, Color32::from_rgb(185, 48, 56)),
                )
            };

            let status_label = if st.is_running { "Ready" } else { "Stopped" };

            egui::CentralPanel::default()
                .frame(
                    egui::Frame::none()
                        .fill(panel_bg)
                        .stroke(border_stroke)
                        .rounding(Rounding::ZERO)
                        .inner_margin(Margin::same(0.0_f32)),
                )
                .show(ui_ctx, |ui| {
                    // Draggable Top Bar
                    let header_resp = egui::Frame::none()
                        .fill(header_bg)
                        .rounding(Rounding::ZERO)
                        .inner_margin(Margin::symmetric(10.0_f32, 6.0_f32))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let dot_color = if st.is_running {
                                    Color32::from_rgb(80, 240, 130)
                                } else {
                                    Color32::from_rgb(240, 80, 80)
                                };
                                let (dot_rect, _) = ui.allocate_exact_size(
                                    Vec2::splat(8.0_f32),
                                    egui::Sense::hover(),
                                );
                                ui.painter()
                                    .circle_filled(dot_rect.center(), 4.0_f32, dot_color);

                                ui.label(
                                    RichText::new("Xtranslate Pop-up")
                                        .strong()
                                        .color(Color32::from_rgb(255, 110, 110)),
                                );
                                ui.label(
                                    RichText::new(status_label)
                                        .small()
                                        .color(Color32::from_rgb(185, 170, 175)),
                                );

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("X")
                                            .on_hover_text("Close pop-up panel")
                                            .clicked()
                                        {
                                            st.open = false;
                                            changed_data = true;
                                            ui_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                                        }

                                        let pin_lbl =
                                            if st.always_on_top { "Pin: ON" } else { "Pin: OFF" };
                                        if ui
                                            .small_button(pin_lbl)
                                            .on_hover_text("Toggle Always on Top")
                                            .clicked()
                                        {
                                            st.always_on_top = !st.always_on_top;
                                            changed_data = true;
                                            let lvl = if st.always_on_top {
                                                WindowLevel::AlwaysOnTop
                                            } else {
                                                WindowLevel::Normal
                                            };
                                            ui_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(
                                                lvl,
                                            ));
                                        }

                                        let compact_lbl = if st.compact { "Full" } else { "Mini" };
                                        if ui.small_button(compact_lbl).clicked() {
                                            st.compact = !st.compact;
                                        }

                                        let bg_lbl =
                                            if st.clear_bg { "Box: OFF" } else { "Box: Glass" };
                                        if ui
                                            .small_button(bg_lbl)
                                            .on_hover_text("Toggle background between translucent Glass and transparent No-Box")
                                            .clicked()
                                        {
                                            st.clear_bg = !st.clear_bg;
                                            changed_data = true;
                                        }

                                        let run_lbl = if st.is_running { "Stop" } else { "Start" };
                                        if ui.small_button(run_lbl).clicked() {
                                            let next = !st.is_running;
                                            st.set_running(next);
                                            changed_data = true;
                                        }
                                    },
                                );
                            });
                        })
                        .response;

                    // Drag window when dragging empty header area
                    let drag_area = header_resp.interact(egui::Sense::drag());
                    if drag_area.drag_started() {
                        ui_ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }

                    // Optional mini control strip
                    if !st.compact {
                        egui::Frame::none()
                            .inner_margin(Margin::symmetric(10.0_f32, 4.0_f32))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for (flt, lbl) in [
                                        (PopupFilter::All, "All"),
                                        (PopupFilter::Incoming, "IN"),
                                        (PopupFilter::Outgoing, "OUT"),
                                    ] {
                                        let active = st.filter == flt;
                                        let btn =
                                            egui::Button::new(RichText::new(lbl).small()).fill(
                                                if active {
                                                    Color32::from_rgb(175, 40, 45)
                                                } else {
                                                    Color32::from_rgb(35, 20, 24)
                                                },
                                            );
                                        if ui.add(btn).clicked() {
                                            st.filter = flt;
                                        }
                                    }

                                    ui.add_space(6.0_f32);
                                    ui.label(RichText::new("Opacity").small());
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut st.opacity, 0.10_f32..=0.95_f32)
                                                .show_value(false),
                                        )
                                        .changed()
                                    {
                                        changed_data = true;
                                    }
                                    ui.label(
                                        RichText::new(format!(
                                            "{}%",
                                            (st.opacity * 100.0_f32).round() as u32
                                        ))
                                        .small()
                                        .monospace(),
                                    );

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("Clear").clicked() {
                                                st.captions.clear();
                                                changed_data = true;
                                            }
                                            if ui.small_button("+ Test").clicked() {
                                                st.push_sample_caption();
                                                changed_data = true;
                                            }
                                        },
                                    );
                                });
                            });
                    }

                    // Live Captions Stream inside Pop-up
                    egui::Frame::none()
                        .inner_margin(Margin::symmetric(10.0_f32, 6.0_f32))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_source("popup_captions_scroll")
                                .auto_shrink([false, false])
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    let filter = st.filter;
                                    let filtered: Vec<&PopupCaption> = st
                                        .captions
                                        .iter()
                                        .filter(|c| match filter {
                                            PopupFilter::All => true,
                                            PopupFilter::Incoming => c.is_incoming,
                                            PopupFilter::Outgoing => !c.is_incoming,
                                        })
                                        .collect();

                                    if filtered.is_empty() {
                                        ui.label(
                                            RichText::new(
                                                "Pop-up ready. Drag top bar to move anywhere over games/Discord.",
                                            )
                                            .small()
                                            .italics()
                                            .color(Color32::from_rgb(165, 150, 155)),
                                        );
                                    } else {
                                        for cap in filtered {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new(&cap.tag)
                                                        .monospace()
                                                        .strong()
                                                        .color(cap.color),
                                                );
                                                ui.label(
                                                    RichText::new(&cap.text)
                                                        .size(14.0_f32)
                                                        .color(Color32::WHITE),
                                                );
                                            });
                                        }
                                    }
                                });
                        });
                });

            let alpha_byte = (st.opacity.clamp(0.10_f32, 0.95_f32) * 255.0_f32).round() as u8;
            let desired = (alpha_byte, st.clear_bg);
            let settings_changed = st.last_applied != Some(desired);
            (alpha_byte, st.clear_bg, settings_changed, changed_data)
        };

        if sync_root {
            ui_ctx.request_repaint_of(ViewportId::ROOT);
        }

        if ensure_popup_layered(POPUP_TITLE, alpha_byte, clear_bg, settings_changed) {
            shared_for_cb.lock().unwrap().last_applied = Some((alpha_byte, clear_bg));
        }
    });
}

#[cfg(windows)]
fn ensure_popup_layered(title: &str, alpha: u8, clear_bg: bool, settings_changed: bool) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowLongW, GetWindowThreadProcessId, SetLayeredWindowAttributes,
        SetWindowLongW, SetWindowPos, GWL_EXSTYLE, LWA_ALPHA, LWA_COLORKEY, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_LAYERED,
    };

    let wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(wide_title.as_ptr())) else {
            return false;
        };
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != std::process::id() {
            return false;
        }

        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let missing_layered = (ex_style & WS_EX_LAYERED.0 as i32) == 0;
        if missing_layered {
            SetWindowLongW(hwnd, GWL_EXSTYLE, ex_style | WS_EX_LAYERED.0 as i32);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }

        if missing_layered || settings_changed {
            let (colorkey, flags) = if clear_bg {
                // Key RGB(2, 2, 2) -> COLORREF 0x00020202
                (COLORREF(0x0002_0202), LWA_COLORKEY | LWA_ALPHA)
            } else {
                (COLORREF(0), LWA_ALPHA)
            };
            SetLayeredWindowAttributes(hwnd, colorkey, alpha, flags).is_ok()
        } else {
            true
        }
    }
}

#[cfg(not(windows))]
fn ensure_popup_layered(
    _title: &str,
    _alpha: u8,
    _clear_bg: bool,
    _settings_changed: bool,
) -> bool {
    true
}
