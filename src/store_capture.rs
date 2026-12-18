//! Offline, read-only UI fixture for repeatable English Store screenshots.
//! Run with cargo run --features store-capture -- --store-capture
use super::*;
use egui::{Event, ViewportCommand};

const PAGES: [(&str, Option<SettingsTab>); 5] = [
    ("01-conversation", None),
    ("02-voices", Some(SettingsTab::Voices)),
    ("03-models", Some(SettingsTab::Api)),
    ("04-home", None),
    ("05-login", None),
];

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1584., 1008.])
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        "Xtranslate UI review",
        options,
        Box::new(|cc| {
            design::install(&cc.egui_ctx);
            let cfg = Config {
                tour_completed: true,
                direction: Direction::TwoWay,
                incoming_voice: Some("Aoede".into()),
                outgoing_voice: Some("Puck".into()),
                // Only render the configured button state. Never load user settings.
                gemini_api_key: "offline-fixture".into(),
                ..Default::default()
            };
            let mut app = LiveTransApp::with_config(Arc::new(Runtime::new().unwrap()), cfg, None);
            app.auth.session = Some(auth::AuthSession::guest());
            app.auth.show_login = false;
            app.start_demo_preview();
            app.demo_started_at = Some(Instant::now() - Duration::from_secs(3));
            app.advance_demo_preview();
            Box::new(Capture {
                app,
                page: 0,
                frames: 0,
            })
        }),
    )
}
struct Capture {
    app: LiveTransApp,
    page: usize,
    frames: usize,
}
impl eframe::App for Capture {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        input
            .events
            .retain(|e| matches!(e, Event::Screenshot { .. }));
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.page >= PAGES.len() {
            return;
        }
        if self.frames == 0 && self.page == 0 {
            ctx.set_pixels_per_point(ctx.screen_rect().width() * ctx.pixels_per_point() / 1184.);
        }
        if let Some(image) = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                if let Event::Screenshot { image, .. } = e {
                    Some(image.clone())
                } else {
                    None
                }
            })
        }) {
            let dir = std::path::Path::new("target/Store-1.0.1.0/Screenshots");
            std::fs::create_dir_all(dir).unwrap();
            let path = dir.join(format!("{}.png", PAGES[self.page].0));
            let file = std::fs::File::create(&path).unwrap();
            let mut encoder = png::Encoder::new(
                std::io::BufWriter::new(file),
                image.width() as u32,
                image.height() as u32,
            );
            encoder.set_color(png::ColorType::Rgb);
            let rgb: Vec<_> = image
                .pixels
                .iter()
                .flat_map(|p| [p.r(), p.g(), p.b()])
                .collect();
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&rgb).unwrap();
            writer.finish().unwrap();
            println!("{} {}x{}", path.display(), image.width(), image.height());
            self.page += 1;
            self.frames = 0;
            if self.page == PAGES.len() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            self.app.clear_all();
            self.app.settings = PAGES[self.page].1;
            self.app.config.gemini_api_key.clear();
        }
        if PAGES[self.page].0 == "05-login" {
            self.app.auth.session = None;
            auth::ui::draw_login_screen(&mut self.app.auth, &self.app.rt, ctx, &mut self.app.logo);
        } else {
            egui::CentralPanel::default()
                .frame(design::canvas(ctx))
                .show(ctx, |ui| self.app.draw_body(ui, ctx));
        }
        self.frames += 1;
        if self.frames == 6 {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot);
        }
        assert!(self.frames < 120, "No screenshot received");
        ctx.request_repaint();
    }
}
