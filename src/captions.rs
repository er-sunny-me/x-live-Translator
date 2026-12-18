//! Shape the whole caption, including Indic clusters and mixed RTL/LTR runs.
//! Keep the two viewports' layout caches independent.
use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache};
use eframe::egui::{self, Color32};
use std::{cell::RefCell, collections::VecDeque, sync::Arc};

thread_local! {
    static FONTS: RefCell<(FontSystem, SwashCache)> =
        RefCell::new((FontSystem::new(), SwashCache::new()));
}

pub struct Caption {
    pub tag: String,
    pub text: String,
    pub color: Color32,
    pub is_incoming: bool,
    pub demo: bool,
    layouts: [Layout; 2],
}

#[derive(Default)]
struct Layout {
    pixels: usize,
    scale: f32,
    height: usize,
    texture: Option<egui::TextureHandle>,
}

#[derive(Default)]
pub struct History(pub VecDeque<Caption>);

impl History {
    pub fn push(&mut self, tag: &str, text: String, color: Color32) {
        if self.0.len() >= 200 {
            self.0.pop_front();
        }
        self.0.push_back(Caption {
            tag: tag.to_owned(),
            text,
            color,
            is_incoming: tag.contains("[IN "),
            demo: tag.starts_with("[DEMO]"),
            layouts: Default::default(),
        });
    }
    pub fn clear_demo(&mut self) {
        self.0.retain(|c| !c.demo);
    }
}

fn layout(fonts: &mut FontSystem, text: &str, width: usize, scale: f32) -> Buffer {
    let mut buffer = Buffer::new(fonts, Metrics::new(16. * scale, 25. * scale));
    buffer.set_size(fonts, Some(width as f32), None);
    buffer.set_text(
        fonts,
        text,
        &Attrs::new().family(Family::Name("Segoe UI")),
        Shaping::Advanced,
    );
    buffer.shape_until_scroll(fonts, false);
    buffer
}

impl Caption {
    pub fn show(&mut self, ui: &mut egui::Ui, popup: bool) {
        let title = match (self.is_incoming, self.tag.contains("TRANS")) {
            (true, false) => "Incoming",
            (true, true) => "Translation for you",
            (false, false) => "You",
            (false, true) => "Your translation",
        };
        let title = if self.demo {
            format!("Demo   /   {title}")
        } else {
            title.into()
        };
        ui.label(crate::design::bold(title, 13.).color(self.color));
        self.show_text(ui, popup);
    }
    pub fn show_text(&mut self, ui: &mut egui::Ui, popup: bool) {
        if self.text.is_ascii() {
            if ui
                .add(
                    egui::Label::new(
                        egui::RichText::new(&self.text)
                            .size(17.)
                            .color(Color32::WHITE),
                    )
                    .sense(egui::Sense::click())
                    .wrap(true),
                )
                .on_hover_text("Click to copy caption")
                .clicked()
            {
                ui.output_mut(|o| o.copied_text = self.text.clone());
            }
        } else {
            let slot = &mut self.layouts[usize::from(popup)];
            let scale = ui.ctx().pixels_per_point();
            let max = ui.ctx().input(|i| i.max_texture_side).min(4096);
            let width = ((ui.available_width() * scale).floor() as usize).clamp(1, max);
            if slot.pixels != width || slot.scale != scale {
                *slot = Layout {
                    pixels: width,
                    scale,
                    ..Default::default()
                };
            }
            FONTS.with(|font_cell| {
                let (fonts, cache) = &mut *font_cell.borrow_mut();
                let mut prepared = None;
                if slot.height == 0 {
                    let buffer = layout(fonts, &self.text, width, scale);
                    slot.height = buffer
                        .layout_runs()
                        .map(|r| (r.line_top + r.line_height).ceil() as usize)
                        .last()
                        .unwrap_or(1)
                        .max(1);
                    prepared = Some(buffer);
                }
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(width as f32, slot.height as f32) / scale,
                    egui::Sense::click(),
                );
                if !ui.is_rect_visible(rect) {
                    slot.texture = None;
                    return;
                }
                if response.on_hover_text("Click to copy caption").clicked() {
                    ui.output_mut(|o| o.copied_text = self.text.clone());
                }
                // Bound raster memory even for unusually long model responses.
                let min_y = (((ui.clip_rect().top() - rect.top()).max(0.) * scale) as usize)
                    .min(slot.height - 1);
                let page = if slot.height > max {
                    min_y.saturating_sub(32)
                } else {
                    0
                };
                let height = (slot.height - page).min(max);
                let texture = slot.texture.get_or_insert_with(|| {
                    let buffer =
                        prepared.unwrap_or_else(|| layout(fonts, &self.text, width, scale));
                    let mut image = egui::ColorImage::new([width, height], Color32::TRANSPARENT);
                    buffer.draw(
                        fonts,
                        cache,
                        Color::rgb(245, 245, 248),
                        |x, y, _, _, color| {
                            let y = y - page as i32;
                            if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height {
                                let (r, g, b, a) = color.as_rgba_tuple();
                                let pixel = &mut image[(x as usize, y as usize)];
                                if a > pixel.a() {
                                    *pixel = Color32::from_rgba_unmultiplied(r, g, b, a);
                                }
                            }
                        },
                    );
                    ui.ctx()
                        .load_texture("caption", Arc::new(image), egui::TextureOptions::LINEAR)
                });
                let dest = egui::Rect::from_min_size(
                    rect.min + egui::vec2(0., page as f32 / scale),
                    egui::vec2(width as f32, height as f32) / scale,
                );
                ui.painter().image(
                    texture.id(),
                    dest,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
                if slot.height > max {
                    slot.texture = None;
                }
            });
        }
        ui.add_space(5.);
    }
}

#[test]
fn history_is_bounded_and_demo_does_not_erase_real_captions() {
    let mut h = History::default();
    for _ in 0..205 {
        h.push("[OUT TRANS]", "hello".into(), Color32::WHITE);
    }
    h.push("[DEMO] [IN  TRANS]", "नमस्ते".into(), Color32::WHITE);
    assert_eq!(h.0.len(), 200);
    assert!(h.0.back().unwrap().is_incoming);
    h.clear_demo();
    assert_eq!(h.0.len(), 199);
}

#[cfg(all(windows, test))]
#[test]
fn windows_multilingual_caption_shaping() {
    let mut fonts = FontSystem::new();
    for text in [
        "नमस्ते दुनिया",
        "क्या आप मुझे सुन रहे हैं?",
        "বাংলা",
        "தமிழ்",
        "ગુજરાતી",
        "ਪੰਜਾਬੀ",
        "తెలుగు",
        "ಕನ್ನಡ",
        "മലയാളം",
        "مرحبا",
        "اردو",
        "שלום",
        "สวัสดี",
        "हिन्दी English 123",
        "Ελληνικά",
        "Привет",
        "中文",
        "日本語",
        "한국어",
        "Tiếng Việt",
    ] {
        let buffer = layout(&mut fonts, text, 425, 1.25);
        let ids: Vec<_> = buffer
            .layout_runs()
            .flat_map(|run| run.glyphs.iter().map(|g| g.glyph_id))
            .collect();
        assert!(
            !ids.is_empty() && !ids.contains(&0),
            "Missing glyph in {text}"
        );
    }
}
