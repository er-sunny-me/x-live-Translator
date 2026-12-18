#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod auth;
mod captions;
mod config;
mod design;
mod gemini;
mod home;
mod languages;
mod logger;
mod popup;
mod preview;
mod settings;
#[cfg(feature = "store-capture")]
mod store_capture;
mod support;
use settings::SettingsTab;

use anyhow::Result;
use audio::vbcable;
use config::{Config, Direction, MicOutput};
use eframe::egui;
use gemini::session::{CaptionEvent, CaptionKind, SessionType};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;
use tokio::sync::mpsc;

enum UiEvent {
    Ready(SessionType, bool),
    Loopback(bool),
    Status(String),
    RouteFailed(String),
    Stopped(Option<String>),
}

pub fn main() -> eframe::Result<()> {
    #[cfg(feature = "store-capture")]
    if std::env::args().any(|a| a == "--store-capture") {
        return store_capture::run();
    }
    logger::init();

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed to create tokio runtime"),
    );

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../Assets/Square150x150Logo.png"
                ))
                .expect("bundled app icon"),
            )
            .with_inner_size([1060.0, 700.0])
            .with_min_inner_size([460.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Xtranslate",
        options,
        Box::new(|cc| {
            design::install(&cc.egui_ctx);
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
    auto_mic_name: Option<String>,
    auto_output_name: Option<String>,
    running_processes: Vec<String>,
    cable: Option<vbcable::Route>,
    status_message: Option<String>,
    panel: Arc<Mutex<popup::PopupSharedState>>,
    route_failed: bool,
    loopback_ready: bool,
    settings: Option<SettingsTab>,
    models: settings::ModelPicker,
    preview: preview::Preview,
    show_tour: bool,
    tour_step: u8,
    demo_active: bool,
    demo_step: usize,
    demo_started_at: Option<Instant>,
    has_demo_captions: bool,
    caption_filter: popup::PopupFilter,
    logo: Option<egui::TextureHandle>,
    auth: auth::AuthState,
}

impl LiveTransApp {
    fn new(rt: Arc<Runtime>) -> Self {
        let (config, status_message) = match Config::load() {
            Ok(c) => (c, None),
            Err(e) => (
                Config {
                    load_failed: true,
                    ..Default::default()
                },
                Some(format!(
                    "Settings could not be loaded: {e}. The original file has been preserved."
                )),
            ),
        };
        let mut app = Self::with_config(rt, config, status_message);
        app.auth = auth::AuthState::load_or_default();
        app
    }

    fn with_config(rt: Arc<Runtime>, config: Config, status_message: Option<String>) -> Self {
        let show_tour = false; // The welcome screen replaces the automatic tour. More can replay it.
        let panel = Arc::new(Mutex::new(popup::PopupSharedState {
            prefs: config.popup.clone(),
            ..Default::default()
        }));
        let (input_devices, output_devices) = Self::refresh_devices();
        let auto_mic_name = audio::devices::resolved_default_physical_input_name();
        let auto_output_name = audio::devices::resolved_default_physical_output_name();
        let running_processes = audio::wasapi_loopback::list_running_processes();
        let cable = Self::call_route(&config);
        Self {
            config,
            rt,
            is_running: false,
            ready: [false; 2],
            stop_tx: None,
            ui_rx: None,
            input_devices,
            output_devices,
            auto_mic_name,
            auto_output_name,
            running_processes,
            cable,
            status_message,
            panel,
            route_failed: false,
            loopback_ready: false,
            settings: None,
            models: Default::default(),
            preview: Default::default(),
            show_tour,
            tour_step: 0,
            demo_active: false,
            demo_step: 0,
            demo_started_at: None,
            has_demo_captions: false,
            caption_filter: popup::PopupFilter::All,
            logo: None,
            auth: auth::AuthState::default(),
        }
    }

    fn call_route(cfg: &Config) -> Option<vbcable::Route> {
        if cfg.mic_output() == MicOutput::VbCable {
            vbcable::detect().ok()
        } else {
            None
        }
    }

    fn refresh_devices() -> (Vec<String>, Vec<String>) {
        let mut inputs = vec!["Default".to_string()];
        let mut outputs = vec!["Default".to_string()];

        if let Ok(devices) = audio::devices::list_input_devices() {
            for dev in devices {
                if !dev.is_virtual {
                    inputs.push(dev.name);
                }
            }
        }
        if let Ok(devices) = audio::devices::list_output_devices() {
            for dev in devices {
                if !dev.is_virtual {
                    outputs.push(dev.name);
                }
            }
        }
        (inputs, outputs)
    }

    fn push_caption(&mut self, tag: &str, text: String, color: egui::Color32) {
        self.panel.lock().unwrap().captions.push(tag, text, color);
    }

    fn clear_all(&mut self) {
        self.clear_demo_captions();
        self.panel.lock().unwrap().captions.0.clear();
    }

    fn refresh_audio(&mut self) {
        (self.input_devices, self.output_devices) = Self::refresh_devices();
        self.auto_mic_name = audio::devices::resolved_default_physical_input_name();
        self.auto_output_name = audio::devices::resolved_default_physical_output_name();
        self.running_processes = audio::wasapi_loopback::list_running_processes();
        self.cable = Self::call_route(&self.config);
    }

    fn clear_demo_captions(&mut self) {
        self.demo_active = false;
        self.demo_step = 0;
        self.demo_started_at = None;
        if self.has_demo_captions {
            self.panel.lock().unwrap().captions.clear_demo();
            self.has_demo_captions = false;
        }
    }

    fn start_demo_preview(&mut self) {
        if self.is_running {
            return;
        }
        self.clear_demo_captions();
        self.caption_filter = popup::PopupFilter::All;
        self.demo_active = true;
        self.demo_step = 0;
        self.demo_started_at = Some(Instant::now());
        self.has_demo_captions = true;
        self.advance_demo_preview();
    }

    fn advance_demo_preview(&mut self) {
        if !self.demo_active {
            return;
        }
        let Some(started) = self.demo_started_at else {
            self.demo_active = false;
            return;
        };
        let elapsed = started.elapsed().as_secs_f32();
        if self.demo_step == 0 {
            self.push_caption(
                "[DEMO] [IN  HEARD]",
                "Hey, can you hear me clearly on voice chat?".to_string(),
                egui::Color32::from_rgb(180, 210, 230),
            );
            self.push_caption(
                "[DEMO] [IN  TRANS]",
                "क्या आप मुझे वॉइस चैट पर साफ़ सुन पा रहे हैं?".to_string(),
                egui::Color32::from_rgb(100, 225, 255),
            );
            self.demo_step = 1;
        }
        if self.demo_step == 1 && elapsed >= 0.9 {
            self.push_caption(
                "[DEMO] [OUT YOU  ]",
                "हाँ, बिल्कुल साफ़! अब मैच शुरू कर रहा हूँ।".to_string(),
                egui::Color32::from_rgb(190, 225, 190),
            );
            self.demo_step = 2;
        }
        if self.demo_step == 2 && elapsed >= 1.8 {
            self.push_caption(
                "[DEMO] [OUT TRANS]",
                "Yes, crystal clear! Starting the match now.".to_string(),
                egui::Color32::from_rgb(120, 250, 140),
            );
            self.demo_active = false;
        }
    }

    fn complete_tour(&mut self) {
        self.show_tour = false;
        if self.config.tour_completed || self.config.load_failed {
            return;
        }
        self.config.tour_completed = true;
        if let Err(e) = self.config.save() {
            self.config.tour_completed = false;
            self.status_message = Some(format!("Settings save failed: {e}"));
        }
    }

    fn draw_tour_modal(&mut self, ctx: &egui::Context) {
        if !self.show_tour {
            return;
        }

        let modal_frame = egui::Frame::window(&ctx.style())
            .fill(design::CARD)
            .stroke(egui::Stroke::new(1.5_f32, design::EDGE))
            .inner_margin(egui::Margin::same(16.0));
        let body_color = egui::Color32::from_rgb(235, 228, 228);

        egui::Window::new(
            egui::RichText::new("Welcome to Xtranslate — Quick Tour")
                .strong()
                .color(egui::Color32::WHITE),
        )
        .frame(modal_frame)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .fixed_size([(ctx.screen_rect().width()-72.).clamp(300.,500.), 360.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Step {} / 3", self.tour_step + 1))
                        .strong()
                        .color(egui::Color32::from_rgb(255, 115, 115)),
                );
            });
            ui.separator();
            ui.add_space(6.0);

            match self.tour_step {
                0 => {
                    ui.heading(
                        egui::RichText::new("Live translation")
                            .color(egui::Color32::WHITE),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Listen translates incoming audio into your language. Choose a source in Settings > Audio to follow a browser, game or call.",
                        )
                        .color(body_color),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(
                            "Speak translates your microphone into the target language.",
                        )
                        .color(body_color),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Two-way translates both sides of a conversation. Use headphones to help prevent echoes.",
                        )
                        .color(body_color),
                    );
                }
                1 => {
                    ui.heading(
                        egui::RichText::new("API Key & Instant Demo Mode")
                            .color(egui::Color32::WHITE),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Open Settings > API and enter your Google AI Studio key. Pick separate voices under Settings > Voices. Starting translation sends the selected audio to Gemini. Usage limits and charges may apply.",
                        )
                        .color(body_color),
                    );
                    ui.add_space(6.0);
                    ui.hyperlink_to(
                        "Get a Gemini API Key (https://aistudio.google.com/apikey)",
                        "https://aistudio.google.com/apikey",
                    );
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new(
                            "Preview an English and Hindi conversation offline. No microphone or API key needed.",
                        )
                        .color(body_color),
                    );
                    ui.add_space(4.0);
                    let demo_btn = egui::Button::new(
                        egui::RichText::new("Try Demo Preview").color(egui::Color32::WHITE),
                    )
                    .fill(design::PRIMARY);
                    if ui.add(demo_btn).clicked() {
                        self.start_demo_preview();
                    }
                    if self.has_demo_captions {
                        egui::ScrollArea::vertical().max_height(115.).stick_to_bottom(true).show(ui,|ui|{
                            for line in &mut self.panel.lock().unwrap().captions.0 {
                                if line.demo {line.show(ui, false);}
                            }
                        });
                    }
                }
                _ => {
                    ui.heading("Sending translated speech to a call");
                    ui.add_space(8.);
                    ui.label("Incoming audio, local listening and captions work without VB-CABLE.");
                    ui.add_space(8.);
                    ui.label("For calls, choose Speak or Two-way. In Settings > Audio, enable Send my translated voice to the call. Xtranslate automatically selects the VB-CABLE playback device.");
                    ui.add_space(8.);
                    ui.label("In Discord or Meet, choose CABLE Output as the microphone. Keep your headphones as the output device.");
                }
            }

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Skip Tour").clicked() {
                    self.complete_tour();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let primary_fill = design::PRIMARY;
                    if self.tour_step < 2 {
                        let next_btn = egui::Button::new(
                            egui::RichText::new("Next").color(egui::Color32::WHITE),
                        )
                        .fill(primary_fill);
                        if ui.add(next_btn).clicked() {
                            self.tour_step += 1;
                        }
                    } else {
                        let finish_btn = egui::Button::new(
                            egui::RichText::new("Finish").color(egui::Color32::WHITE),
                        )
                        .fill(primary_fill);
                        if ui.add(finish_btn).clicked() {
                            self.complete_tour();
                        }
                    }
                    if ui
                        .add_enabled(self.tour_step > 0, egui::Button::new("Back"))
                        .clicked()
                    {
                        self.tour_step -= 1;
                    }
                });
            });
        });
    }

    fn connection_label(&self) -> &'static str {
        if self.stop_tx.is_none() {
            return "Stopping...";
        }
        if self.config.direction.mic() && self.config.echo_protection && audio::protecting_mic() {
            return "Translating - mic paused";
        }
        if self.config.direction.system() && !self.loopback_ready {
            return "Waiting for system audio";
        }
        if self.config.direction.ready(self.ready) {
            if self.route_failed {
                return "Outgoing captions only";
            }
            return "Ready";
        }
        match self.ready {
            [true, true] => "Ready",
            [false, true] => "Mic ready | System offline",
            [true, false] => "System ready | Mic offline",
            _ => "Connecting...",
        }
    }

    fn start_translation(&mut self, ctx: &egui::Context) {
        if self.is_running || self.show_tour || self.config.load_failed {
            return;
        }

        if self.config.gemini_api_key.trim().is_empty() || self.config.validate_models().is_err() {
            self.settings = Some(SettingsTab::Api);
        }
        if let Err(e) = self.config.validate() {
            self.status_message = Some(e.to_string());
            return;
        }

        if let Err(e) = self.config.save() {
            self.status_message = Some(format!("Settings save failed: {e}"));
            return;
        }
        self.refresh_audio();
        self.route_failed = false;
        self.loopback_ready = false;
        self.clear_demo_captions();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let (ui_tx, ui_rx) = mpsc::unbounded_channel();

        self.stop_tx = Some(stop_tx);
        self.ui_rx = Some(ui_rx);
        self.caption_filter = popup::PopupFilter::All;
        self.is_running = true;
        self.ready = [false; 2];
        self.status_message = None;
        let panel = self.panel.clone();
        let repaint = ctx.clone();
        let config_clone = self.config.clone();
        let rt_clone = self.rt.clone();

        std::thread::spawn(move || {
            let _guard = rt_clone.enter();
            let err_msg = match run_translation_session(
                config_clone,
                rt_clone,
                stop_rx,
                ui_tx.clone(),
                panel,
                repaint,
            ) {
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
                UiEvent::Loopback(ready) => self.loopback_ready = ready,
                UiEvent::Ready(kind, value) => self.ready[kind as usize] = value,
                UiEvent::RouteFailed(msg) => {
                    self.route_failed = true;
                    self.status_message = Some(msg);
                }
                UiEvent::Status(msg) => {
                    self.status_message = Some(msg);
                }
                UiEvent::Stopped(err) => {
                    self.is_running = false;
                    self.stop_tx = None;
                    if let Some(e) = err {
                        self.status_message = Some(e);
                    }
                }
            }
        }
    }
}

impl LiveTransApp {
    fn recovery(&mut self, ui: &mut egui::Ui) {
        if self.config.load_failed {
            ui.colored_label(egui::Color32::YELLOW,"Settings could not be read. Original file preserved. Retry after restoring the file or back it up and use new settings.");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Retry load").clicked() {
                    match Config::load() {
                        Ok(c) => {
                            self.panel.lock().unwrap().prefs = c.popup.clone();
                            self.config = c;
                            self.status_message = None;
                            self.refresh_audio();
                        }
                        Err(e) => self.status_message = Some(e.to_string()),
                    }
                }
                if ui.button("Back up and recover settings").clicked() {
                    self.status_message = Some(
                        match Config::get_config_path().and_then(|p| self.config.recover(&p)) {
                            Ok(p) => format!("Backup saved to {}", p.display()),
                            Err(e) => format!("Recovery failed: {e}"),
                        },
                    );
                }
            });
        }
    }
}

impl eframe::App for LiveTransApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let was_running = self.is_running;
        let was_demo = self.demo_active;
        self.drain_ui_events();
        self.auth.poll(ctx);
        if self.auth.needs_gate() {
            self.preview.stop();
            let mut panel = self.panel.lock().unwrap();
            panel.open = false;
            panel.action = None;
            panel.last_applied = None;
            drop(panel);
            auth::ui::draw_login_screen(&mut self.auth, &self.rt, ctx, &mut self.logo);
            if !self.auth.needs_gate() {
                ctx.request_repaint();
            }
            return;
        }
        if let Some(message) = self.auth.notice.take() {
            self.status_message = Some(message);
        }
        let action = {
            let mut panel = self.panel.lock().unwrap();
            self.config.popup = panel.prefs.clone();
            panel.action.take()
        };
        match action {
            Some(popup::Action::Start)
                if self.settings.is_none() && !self.show_tour && !self.is_running =>
            {
                self.start_translation(ctx)
            }
            Some(popup::Action::Stop) if self.is_running && self.stop_tx.is_some() => {
                self.stop_translation()
            }
            Some(popup::Action::Clear) => self.clear_all(),
            Some(popup::Action::Demo) if !self.show_tour => self.start_demo_preview(),
            _ => {}
        }
        self.advance_demo_preview();

        if self.is_running {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.demo_active {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        egui::CentralPanel::default()
            .frame(design::canvas(ctx))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!self.show_tour, |ui| {
                    self.draw_body(ui, ctx);
                });
                if self.show_tour {
                    ui.painter().rect_filled(
                        ctx.screen_rect(),
                        0.0,
                        egui::Color32::from_black_alpha(135),
                    );
                }
            });

        if self.settings != Some(SettingsTab::Voices) || self.is_running {
            self.preview.stop();
        }
        self.draw_tour_modal(ctx);
        let open = {
            let mut panel = self.panel.lock().unwrap();
            panel.locked = self.settings.is_some()
                || self.show_tour
                || self.config.load_failed
                || (self.is_running && self.stop_tx.is_none());
            panel.is_running = self.is_running;
            panel.status = if self.is_running {
                match self.connection_label() {
                    "Ready" => "Live",
                    "Translating - mic paused" => "Paused",
                    "Outgoing captions only" => "Text only",
                    "Waiting for system audio" => "No system audio",
                    "Stopping..." => "Stopping",
                    _ => "Connecting",
                }
            } else if self.has_demo_captions {
                "Demo"
            } else {
                "Stopped"
            }
            .into();
            panel.open
        };
        if open {
            popup::show_popup_panel(ctx, &self.panel);
            if was_demo
                || self.demo_active
                || self.is_running
                || was_running
                || action.is_some()
                || ctx.input(|i| i.pointer.any_released())
            {
                ctx.request_repaint_of(popup::popup_viewport_id());
            }
        }
    }
}

fn run_translation_session(
    config: Config,
    rt: Arc<Runtime>,
    stop_rx: tokio::sync::oneshot::Receiver<()>,
    ui_tx: mpsc::UnboundedSender<UiEvent>,
    panel: Arc<Mutex<popup::PopupSharedState>>,
    repaint: egui::Context,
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

    let caption_forwarder = rt.spawn(async move {
        while let Some(caption) = caption_rx.recv().await {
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
            // A minimized root window must not stall the floating caption stream.
            let open = {
                let mut state = panel.lock().unwrap();
                state.captions.push(tag, caption.text, color);
                state.open
            };
            repaint.request_repaint_of(egui::ViewportId::ROOT);
            if open {
                repaint.request_repaint_of(popup::popup_viewport_id());
            }
        }
    });

    let monitor = (config.echo_protection
        && config.mic_output() == MicOutput::VbCable
        && config.direction.system())
    .then(audio::monitor::Monitor::default);
    // 1. Native Windows WASAPI Loopback capture for incoming system audio
    #[cfg(windows)]
    let _loopback_handle = if !config.direction.system() {
        None
    } else {
        match audio::wasapi_loopback::start_wasapi_loopback(
            system_audio_tx.clone(),
            config.system_audio_device.clone(),
            config.target_process.clone(),
            monitor.clone(),
            ui_tx.clone(),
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
        MicOutput::VbCable => Some(audio::vbcable::start(
            echo.as_ref().map(|r| r.virtual_output.clone()),
        )),
        MicOutput::Off | MicOutput::Captions => None,
    };
    let (_outgoing_stream, outgoing_playback) = match outgoing {
        Some(Ok((stream, handle))) => (Some(stream), Some(handle)),
        Some(Err(e)) => {
            let _ = ui_tx.send(UiEvent::RouteFailed(format!(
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

    let protect_virtual =
        config.echo_protection && output == MicOutput::VbCable && outgoing_playback.is_some();
    let incoming_config = gemini::session::SessionConfig::from_settings(
        &config,
        SessionType::Incoming,
        protect_virtual,
        echo.clone(),
    );
    let outgoing_config = gemini::session::SessionConfig::from_settings(
        &config,
        SessionType::Outgoing,
        protect_virtual,
        echo,
    );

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
        if result
            .as_ref()
            .is_err_and(|e| e.is::<gemini::session::SetupRejected>())
        {
            anyhow::bail!("{:?} setup rejected for {}. Check the API key, model access, quota and voice in Settings.", cfg.session_type, gemini::models::label(&cfg.model));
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
