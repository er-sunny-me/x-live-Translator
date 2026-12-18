use crate::captions::History;
use eframe::egui::{
    self, Color32, Margin, RichText, Rounding, Stroke, Vec2, ViewportBuilder, ViewportCommand,
    ViewportId, WindowLevel,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const POPUP_TITLE: &str = "Xtranslate Live Pop-up";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PopupFilter {
    All,
    Incoming,
    Outgoing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub always_on_top: bool,
    pub opacity: f32,
    pub clear_bg: bool,
    pub compact: bool,
    pub filter: PopupFilter,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            always_on_top: true,
            opacity: 0.90,
            clear_bg: false,
            compact: false,
            filter: PopupFilter::All,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Action {
    Start,
    Stop,
    Clear,
    Demo,
}

#[derive(Default)]
pub struct PopupSharedState {
    pub open: bool,
    pub prefs: Preferences,
    pub status: String,
    pub is_running: bool,
    pub locked: bool,
    pub action: Option<Action>,
    pub captions: History,
    pub(crate) last_applied: Option<(u8, bool)>,
}

pub fn popup_viewport_id() -> ViewportId {
    ViewportId::from_hash_of("xtranslate_floating_popup_panel")
}

/// Renders the floating, draggable, always-on-top Pop-up Panel using a
/// deferred secondary viewport so dragging and controls keep working even
/// when the main window is minimized.
pub fn show_popup_panel(ctx: &egui::Context, shared: &Arc<Mutex<PopupSharedState>>) {
    let always_on_top = {
        let mut st = shared.lock().unwrap();
        if !st.open {
            st.last_applied = None;
            return;
        }
        st.prefs.always_on_top
    };

    let viewport_id = popup_viewport_id();
    let level = if always_on_top {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    };
    let builder = ViewportBuilder::default()
        .with_title(POPUP_TITLE)
        .with_inner_size([550.0_f32, 285.0_f32])
        .with_min_inner_size([460.0_f32, 160.0_f32])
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

            let mut changed_data = false;
            if st.is_running {
                ui_ctx.request_repaint_after(Duration::from_millis(100));
            }

            let (panel_bg, header_bg, border_stroke) = if st.prefs.clear_bg {
                (
                    Color32::from_rgb(2, 2, 2),
                    crate::design::CARD,
                    Stroke::NONE,
                )
            } else {
                (
                    crate::design::BASE,
                    crate::design::CARD,
                    Stroke::new(1.5_f32, crate::design::EDGE),
                )
            };

            let status_label = st.status.clone();

            egui::CentralPanel::default()
                .frame(
                    egui::Frame::none()
                        .fill(panel_bg)
                        .stroke(border_stroke)
                        .rounding(Rounding::ZERO)
                        .inner_margin(Margin::same(0.0_f32)),
                )
                .show(ui_ctx, |ui| {
                    ui.spacing_mut().interact_size.y = 22.;
                    ui.spacing_mut().button_padding = egui::vec2(4.,3.);
                    ui.spacing_mut().slider_width = 80.;
                    ui.spacing_mut().item_spacing=egui::vec2(6.,4.);
                    // Draggable Top Bar
                    egui::Frame::none()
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

                                let title=ui.add(egui::Label::new(
                                    RichText::new("Xtranslate").strong().color(crate::design::TEXT)
                                ).sense(egui::Sense::drag()));
                                let status=ui.add(egui::Label::new(
                                    RichText::new(status_label).small().color(crate::design::MUTED)
                                ).sense(egui::Sense::drag()));
                                let space=(ui.available_width()-306.).max(0.);
                                let gap=ui.allocate_response(egui::vec2(space,17.),egui::Sense::drag());
                                if title.drag_started() || status.drag_started() || gap.drag_started(){
                                    ui_ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("X")
                                            .on_hover_text("Close pop-up panel")
                                            .clicked()
                                        {
                                            st.open = false;
                                            st.last_applied = None;
                                            changed_data = true;
                                            ui_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                                        }

                                        let pin_lbl =
                                            if st.prefs.always_on_top { "Pin: ON" } else { "Pin: OFF" };
                                        if ui
                                            .small_button(pin_lbl)
                                            .on_hover_text("Toggle Always on Top")
                                            .clicked()
                                        {
                                            st.prefs.always_on_top = !st.prefs.always_on_top;
                                            changed_data = true;
                                            let lvl = if st.prefs.always_on_top {
                                                WindowLevel::AlwaysOnTop
                                            } else {
                                                WindowLevel::Normal
                                            };
                                            ui_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(
                                                lvl,
                                            ));
                                        }

                                        let compact_lbl = if st.prefs.compact { "Full" } else { "Mini" };
                                        if ui.small_button(compact_lbl).clicked() {
                                            st.prefs.compact = !st.prefs.compact; changed_data=true;
                                        }

                                        let bg_lbl =
                                            if st.prefs.clear_bg { "Box: OFF" } else { "Box: Glass" };
                                        if ui
                                            .small_button(bg_lbl)
                                            .on_hover_text("Toggle background between translucent Glass and transparent No-Box")
                                            .clicked()
                                        {
                                            st.prefs.clear_bg = !st.prefs.clear_bg;
                                            changed_data = true;
                                        }

                                        let run_lbl = if st.is_running { "Stop" } else { "Start" };
                                        if ui.add_enabled(!st.locked,egui::Button::new(run_lbl).small()).clicked() {
                                            st.action=Some(if st.is_running {Action::Stop} else {Action::Start});
                                            changed_data = true;
                                        }
                                    },
                                );
                            });
                        });

                    // Optional mini control strip
                    if !st.prefs.compact {
                        egui::Frame::none()
                            .inner_margin(Margin::symmetric(10.0_f32, 4.0_f32))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for (flt, lbl) in [
                                        (PopupFilter::All, "All"),
                                        (PopupFilter::Incoming, "IN"),
                                        (PopupFilter::Outgoing, "OUT"),
                                    ] {
                                        let active = st.prefs.filter == flt;
                                        let btn =
                                            egui::Button::new(RichText::new(lbl).small()).fill(
                                                if active {
                                                    crate::design::PRIMARY
                                                } else {
                                                    crate::design::FIELD
                                                },
                                            );
                                        if ui.add(btn).clicked() {
                                            st.prefs.filter = flt; changed_data=true;
                                        }
                                    }

                                    ui.add_space(6.0_f32);
                                    ui.label(RichText::new("Opacity").small());
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut st.prefs.opacity, 0.20_f32..=1.0_f32)
                                                .show_value(false),
                                        )
                                        .changed()
                                    {
                                        changed_data = true;
                                    }
                                    ui.label(
                                        RichText::new(format!(
                                            "{}%",
                                            (st.prefs.opacity * 100.0_f32).round() as u32
                                        ))
                                        .small()
                                        .monospace(),
                                    );

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("Clear").clicked() {
                                                st.action=Some(Action::Clear);
                                                changed_data = true;
                                            }
                                            if ui.add_enabled(!st.locked && !st.is_running,egui::Button::new("Demo").small()).clicked() {
                                                st.action=Some(Action::Demo);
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
                                    let filter = st.prefs.filter;
                                    let mut empty=true;
                                    for cap in &mut st.captions.0 {
                                        if match filter {
                                            PopupFilter::All => true,
                                            PopupFilter::Incoming => cap.is_incoming,
                                            PopupFilter::Outgoing => !cap.is_incoming,
                                        } {
                                            empty=false;
                                            cap.show(ui,true);
                                        }
                                    }
                                    if empty { ui.weak("Waiting for captions. Drag the title bar to move this panel."); }
                                });
                        });
                });

            let alpha_byte = (st.prefs.opacity.clamp(0.20_f32, 1.0_f32) * 255.0_f32).round() as u8;
            let desired = (alpha_byte, st.prefs.clear_bg);
            let settings_changed = st.last_applied != Some(desired);
            (alpha_byte, st.prefs.clear_bg, settings_changed, changed_data)
        };

        if sync_root {
            ui_ctx.request_repaint_of(ViewportId::ROOT);
        }

        if settings_changed && ensure_popup_layered(POPUP_TITLE, alpha_byte, clear_bg, settings_changed) {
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
