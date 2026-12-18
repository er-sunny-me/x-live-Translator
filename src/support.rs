use crate::design::{bold, pill, FIELD, ICE, MUTED};
use eframe::egui;

const EMAIL: &str = "er.sunnny.me@gmail.com";
const DISCORD: &str = "https://discord.gg/XGafFDsdKb";

fn draft_url() -> String {
    format!("mailto:{EMAIL}?subject=Xtranslate%20support")
}

pub fn links(ui: &mut egui::Ui) {
    contact_links(ui, false);
}

fn contact_links(ui: &mut egui::Ui, show_addresses: bool) {
    let failed = ui.make_persistent_id("support_mail_failed");
    ui.horizontal_wrapped(|ui| {
        if ui
            .link("Email support")
            .on_hover_text(format!("Open a draft to {EMAIL}"))
            .clicked()
        {
            let unavailable = crate::auth::http::open_url(&draft_url()).is_err();
            ui.data_mut(|data| data.insert_temp(failed, unavailable));
        }
        ui.colored_label(MUTED, "·");
        ui.hyperlink_to("Discord voice support", DISCORD)
            .on_hover_text("Join the Xtranslate server for live voice help");
    });
    if ui.data(|data| data.get_temp::<bool>(failed).unwrap_or_default()) {
        ui.label("Couldn't open your mail app. Copy the address instead.");
        if !show_addresses {
            copy_contact(ui, EMAIL, "Copy email");
        }
    }
    if show_addresses {
        copy_contact(ui, EMAIL, "Copy email");
        copy_contact(ui, DISCORD, "Copy invite");
    }
}

fn copy_contact(ui: &mut egui::Ui, value: &str, label: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(value);
        if ui.small_button(label).clicked() {
            ui.output_mut(|out| out.copied_text = value.to_owned());
        }
    });
}

pub fn details(ui: &mut egui::Ui) {
    ui.label(bold("Support", 16.));
    ui.label("Join Discord for real-time voice help or email us about an issue.");
    contact_links(ui, true);
    ui.colored_label(
        MUTED,
        "Keep API keys and private conversations out of support requests.",
    );
}

pub fn early_access(ui: &mut egui::Ui, compact: bool) {
    egui::Frame::none()
        .fill(FIELD)
        .rounding(10.)
        .inner_margin(egui::Margin::symmetric(12., 8.))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().interact_size.y = 24.;
            ui.spacing_mut().item_spacing.y = 3.;
            ui.horizontal(|ui| {
                ui.label(bold("Xprovider", 16.));
                pill(ui, "Testing", ICE);
            });
            ui.label(if compact {
                "Early access without a personal API key"
            } else {
                "Xprovider is Xtranslate's official service for translation without a personal API key. Join our Discord server and ask the team for early access."
            });
            ui.hyperlink_to("Register on Discord", DISCORD)
                .on_hover_text("Opens the server invite. Complete registration in Discord.");
        });
}

#[test]
fn draft_contains_only_the_support_address_and_subject() {
    assert_eq!(
        draft_url(),
        "mailto:er.sunnny.me@gmail.com?subject=Xtranslate%20support"
    );
}

#[test]
fn registration_and_support_actions_use_the_public_contacts() {
    use egui::*;
    let ctx = Context::default();
    crate::design::install(&ctx);
    let frame = |events: Vec<Event>| {
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(352., 620.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    early_access(ui, true);
                    details(ui);
                });
            },
        )
    };
    let output = frame(vec![]);
    for (label, value) in [
        ("Register on Discord", DISCORD),
        ("Discord voice support", DISCORD),
        ("Copy email", EMAIL),
        ("Copy invite", DISCORD),
    ] {
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {label}"));
        let click = |pressed| {
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ])
            .platform_output
        };
        click(true);
        let result = click(false);
        if label.starts_with("Copy") {
            assert_eq!(result.copied_text, value);
            assert!(result.open_url.is_none());
        } else {
            assert_eq!(
                result.open_url.unwrap().url,
                "https://discord.gg/XGafFDsdKb"
            );
            assert!(result.copied_text.is_empty());
        }
    }
}
