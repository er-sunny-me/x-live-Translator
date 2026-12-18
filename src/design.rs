use eframe::egui::*;

pub const BASE: Color32 = Color32::from_rgb(14, 16, 22);
pub const CARD: Color32 = Color32::from_rgb(24, 27, 36);
pub const FIELD: Color32 = Color32::from_rgb(36, 40, 52);
pub const EDGE: Color32 = Color32::from_rgb(52, 57, 72);
pub const TEXT: Color32 = Color32::from_rgb(244, 246, 252);
pub const MUTED: Color32 = Color32::from_rgb(172, 180, 200);
pub const PRIMARY: Color32 = Color32::from_rgb(202, 46, 67);
pub const ROSE: Color32 = Color32::from_rgb(255, 126, 142);
pub const ICE: Color32 = Color32::from_rgb(119, 205, 255);
pub const MINT: Color32 = Color32::from_rgb(98, 226, 183);

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let root = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("Fonts");
    let mut bold = fonts.families[&FontFamily::Proportional].clone();
    for (file, family) in [
        (
            "segoeui.ttf",
            fonts.families.get_mut(&FontFamily::Proportional).unwrap(),
        ),
        ("seguisb.ttf", &mut bold),
    ] {
        if let Ok(bytes) = std::fs::read(root.join(file)) {
            fonts
                .font_data
                .insert(file.into(), FontData::from_owned(bytes));
            family.insert(0, file.into());
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), bold);
    ctx.set_fonts(fonts);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(8., 6.);
        s.spacing.button_padding = vec2(12., 6.);
        s.spacing.interact_size.y = 34.;
        s.spacing.icon_width = 17.;
        s.spacing.icon_spacing = 7.;
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Small, FontId::proportional(13.));
        let v = &mut s.visuals;
        *v = Visuals::dark();
        v.panel_fill = BASE;
        v.window_fill = CARD;
        v.extreme_bg_color = BASE;
        v.faint_bg_color = FIELD;
        v.window_rounding = 12.0.into();
        v.window_stroke = Stroke::new(1_f32, EDGE);
        v.hyperlink_color = ROSE;
        v.selection.bg_fill = Color32::from_rgb(105, 43, 60);
        v.selection.stroke = Stroke::new(1.5_f32, ROSE);
        let w = &mut v.widgets;
        for (widget, fill, border, fg) in [
            (
                &mut w.noninteractive,
                CARD,
                EDGE,
                Color32::from_rgb(213, 218, 232),
            ),
            (&mut w.inactive, FIELD, EDGE, TEXT),
            (&mut w.hovered, Color32::from_rgb(48, 54, 70), MUTED, TEXT),
            (&mut w.active, Color32::from_rgb(65, 47, 62), ROSE, TEXT),
            (&mut w.open, FIELD, ROSE, TEXT),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_fill = fill;
            widget.bg_stroke = Stroke::new(1_f32, border);
            widget.fg_stroke = Stroke::new(1.5_f32, fg);
            widget.rounding = 7.0.into();
            widget.expansion = 0.;
        }
    });
}
pub fn canvas(ctx: &Context) -> Frame {
    Frame::none()
        .fill(BASE)
        .inner_margin(if ctx.screen_rect().width() < 760. {
            12.
        } else {
            22.
        })
}
pub fn card() -> Frame {
    Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1_f32, EDGE))
        .rounding(15.)
        .inner_margin(20.)
}
pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, FontFamily::Name("semibold".into())))
        .color(TEXT)
}
pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    Frame::none()
        .fill(Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            26,
        ))
        .inner_margin(Margin::symmetric(10., 4.))
        .rounding(14.)
        .show(ui, |ui| {
            ui.label(bold(text, 13.).color(color));
        });
}
pub fn wave(ui: &Ui, center: Pos2, color: Color32, scale: f32) {
    for i in -16_i32..=16 {
        let t = i as f32;
        let power = (1. - t.abs() / 17.).powf(1.2);
        let h = (2. + power * (9. + 19. * (t * 1.94 + 1.2).sin().abs())) * scale;
        let pos = center + vec2(t * 6. * scale, 0.);
        ui.painter().rect_filled(
            Rect::from_center_size(pos, vec2(3. * scale, h * 2.)),
            3.,
            color.linear_multiply(0.24 + power * 0.76),
        );
    }
}
pub fn segment(ui: &mut Ui, label: &str, selected: bool, width: f32) -> bool {
    let mut b =
        Button::new(bold(label, 14.).color(if selected { ROSE } else { MUTED })).rounding(8.);
    if selected {
        b = b
            .fill(Color32::from_rgb(64, 35, 48))
            .stroke(Stroke::new(1_f32, Color32::from_rgb(139, 58, 78)));
    }
    ui.add_sized([width, 36.], b).clicked()
}

pub fn brand_icon(ui: &mut Ui, texture: &mut Option<TextureHandle>, size: f32) {
    let logo = texture.get_or_insert_with(|| {
        let icon =
            eframe::icon_data::from_png_bytes(include_bytes!("../Assets/Square150x150Logo.png"))
                .expect("bundled app icon");
        ui.ctx().load_texture(
            "logo",
            ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            TextureOptions::LINEAR,
        )
    });
    ui.image((logo.id(), Vec2::splat(size)));
}
