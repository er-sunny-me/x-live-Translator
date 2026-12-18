use super::{art, http::open_browser, AuthPhase, AuthProvider, AuthState, OAuthConfig};
use crate::design::*;
use eframe::egui::*;
use tokio::runtime::Runtime;

pub fn draw_login_screen(
    auth: &mut AuthState,
    rt: &Runtime,
    ctx: &Context,
    logo: &mut Option<TextureHandle>,
) {
    if ctx.input(|input| input.key_pressed(Key::Escape)) {
        if auth.phase != AuthPhase::Idle || auth.error.is_some() {
            auth.cancel();
        } else if auth.session.is_some() {
            auth.return_to_guest();
        }
    }
    CentralPanel::default()
        .frame(Frame::none().fill(BASE))
        .show(ctx, |ui| {
            let screen = ui.max_rect();
            let wide = screen.width() >= 850.;
            let width = if wide {
                (screen.width() - 72.).min(1080.)
            } else {
                (screen.width() - 28.).min(460.)
            };
            let height = if wide {
                (screen.height() - 64.).clamp(540., 610.)
            } else {
                (screen.height() - 30.).clamp(470., 610.)
            };
            let bounds = Rect::from_center_size(screen.center(), vec2(width, height));
            let left = if wide { width * 0.495 } else { 0. };
            ui.painter().rect_filled(bounds, 21., CARD);
            if wide {
                let art_area = Rect::from_min_size(bounds.min, vec2(left, height));
                art::hero(ui, art_area);
                // Mask the outer corners of the mesh with the canvas color.
                ui.painter()
                    .rect_stroke(bounds.expand(12.), 33., Stroke::new(24_f32, BASE));
                ui.allocate_ui_at_rect(art_area.shrink(32.), |ui| {
                    brand(ui, logo);
                    ui.add_space(height * 0.71 - 70.);
                    ui.label(bold(
                        "Live voice translation",
                        if left < 435. { 27. } else { 31. },
                    ));
                    let intro =
                        "Hear speech in your language and follow both sides with live captions.";
                    ui.label(RichText::new(intro).size(16.).color(MUTED));
                });
            }
            ui.painter()
                .rect_stroke(bounds, 21., Stroke::new(1_f32, EDGE));
            let right = Rect::from_min_max(bounds.min + vec2(left, 0.), bounds.max);
            let inset = if wide {
                (right.width() * 0.093).min(50.)
            } else {
                26.
            };
            let area = right.shrink2(vec2(inset, 18.));
            ui.allocate_ui_at_rect(area, |ui| {
                ui.set_width(area.width());
                let phase = std::mem::discriminant(&auth.phase);
                ScrollArea::vertical()
                    .id_source(("login", phase))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let choosing =
                            auth.phase == AuthPhase::Idle && auth.last_provider.is_none();
                        let needed = if choosing {
                            if wide {
                                475.
                            } else {
                                530.
                            }
                        } else {
                            365.
                        };
                        ui.add_space(((area.height() - needed) * 0.5).max(0.));
                        if !wide {
                            brand(ui, logo);
                            ui.add_space(12.);
                        }
                        match (auth.phase.clone(), auth.last_provider) {
                            (AuthPhase::Idle, None) => options(ui, auth, rt),
                            (AuthPhase::Setup(provider), _) => setup(ui, auth, rt, provider),
                            (AuthPhase::Idle, Some(provider)) => retry(ui, auth, rt, provider),
                            (phase, _) => progress(ui, auth, phase),
                        }
                        ui.add_space(4.);
                        crate::support::links(ui);
                    });
            });
        });
}

fn retry(ui: &mut Ui, auth: &mut AuthState, rt: &Runtime, provider: AuthProvider) {
    ui.label(bold("Sign-in didn’t finish", 25.));
    ui.add_space(5.);
    let hint = format!(
        "Try {} again or choose a different option.",
        provider.label()
    );
    ui.colored_label(MUTED, hint);
    if let Some(message) = &auth.error {
        ui.colored_label(ROSE, message);
    }
    ui.add_space(14.);
    if action(ui, "Try again", true) {
        auth.start_login(rt, provider, ui.ctx());
    }
    if action(ui, "Back to options", false) {
        auth.cancel();
    }
}

fn brand(ui: &mut Ui, logo: &mut Option<TextureHandle>) {
    ui.horizontal(|ui| {
        brand_icon(ui, logo, 36.);
        ui.label(bold("Xtranslate", 22.));
    });
}

fn options(ui: &mut Ui, auth: &mut AuthState, rt: &Runtime) {
    let guest = auth.session.is_some();
    ui.label(bold(if guest { "Sign in" } else { "Welcome" }, 30.));
    ui.colored_label(
        MUTED,
        if guest {
            "Your local settings will stay on this PC."
        } else {
            "Use Xtranslate with or without an account."
        },
    );
    ui.add_space(13.);
    if let Some(err) = &auth.error {
        ui.colored_label(ROSE, err);
    }
    let label = if guest {
        "Back to guest session"
    } else {
        "Continue as guest"
    };
    if choice(ui, AuthProvider::Guest, label, true) {
        if guest {
            auth.return_to_guest();
        } else {
            auth.continue_as_guest();
        }
        return;
    }
    ui.add_space(5.);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
        for side in [-1., 1.] {
            ui.painter().line_segment(
                [
                    r.center() + vec2(64. * side, 0.),
                    r.center() + vec2(r.width() * 0.5 * side, 0.),
                ],
                Stroke::new(1_f32, EDGE),
            );
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            "or sign in with",
            FontId::proportional(14.),
            MUTED,
        );
    });
    ui.add_space(4.);
    for provider in [
        AuthProvider::Google,
        AuthProvider::GitHub,
        AuthProvider::Microsoft,
    ] {
        if choice(
            ui,
            provider,
            provider.label(),
            auth.config.enabled(provider),
        ) {
            auth.start_login(rt, provider, ui.ctx());
        }
        ui.add_space(1.);
    }
    ui.checkbox(
        &mut auth.remember,
        if guest {
            "Remember my sign-in on this PC"
        } else {
            "Remember me on this PC"
        },
    )
    .on_hover_text(
        "Open this profile automatically next time. Translation settings are saved separately.",
    );
    ui.add_space(4.);
    ui.label(
        RichText::new(
            "Gemini Live uses your own API key. Try the offline demo or find Xprovider early access on the home screen.",
        )
        .size(14.)
        .color(MUTED),
    );
}

fn choice(ui: &mut Ui, provider: AuthProvider, label: &str, enabled: bool) -> bool {
    let guest = provider == AuthProvider::Guest;
    let bg = if guest { PRIMARY } else { FIELD };
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
    res.widget_info(|| WidgetInfo::labeled(WidgetType::Button, label));
    let hot = res.hovered() || res.has_focus();
    let fill = if hot {
        if guest {
            Color32::from_rgb(221, 52, 77)
        } else {
            Color32::from_rgb(46, 51, 67)
        }
    } else {
        bg
    };
    ui.painter().rect(
        r,
        10.,
        fill,
        Stroke::new(
            1_f32,
            if hot {
                if guest {
                    ROSE
                } else {
                    MUTED
                }
            } else if guest {
                PRIMARY
            } else {
                EDGE
            },
        ),
    );
    art::mark(
        ui.painter(),
        r.left_center() + vec2(24., 0.),
        provider,
        fill,
    );
    ui.painter().text(
        r.left_center() + vec2(48., -1.),
        Align2::LEFT_CENTER,
        label,
        FontId::new(16., FontFamily::Name("semibold".into())),
        TEXT,
    );
    if !enabled {
        ui.painter().text(
            r.right_center() - vec2(36., 1.),
            Align2::RIGHT_CENTER,
            "Set up",
            FontId::proportional(13.),
            MUTED,
        );
    }
    let pt = r.right_center() - vec2(19., 0.);
    ui.painter().add(Shape::line(
        vec![pt - vec2(3.5, 5.), pt + vec2(1.5, 0.), pt + vec2(-3.5, 5.)],
        Stroke::new(1.6_f32, if guest { TEXT } else { MUTED }),
    ));
    res.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
fn action(ui: &mut Ui, title: &str, primary: bool) -> bool {
    let mut b = Button::new(bold(title, 15.)).rounding(9.);
    if primary {
        b = b.fill(PRIMARY);
    }
    ui.add_sized([ui.available_width(), 42.], b).clicked()
}

fn setup(ui: &mut Ui, auth: &mut AuthState, rt: &Runtime, p: AuthProvider) {
    ui.label(bold(format!("{} sign-in", p.label()), 25.));
    ui.colored_label(MUTED,"This copy of Xtranslate has no client ID for this provider. You can use every translation feature as a guest.");
    ui.add_space(10.);
    let key = match p {
        AuthProvider::Google => "GOOGLE_CLIENT_ID",
        AuthProvider::GitHub => "GITHUB_CLIENT_ID",
        AuthProvider::Microsoft => "MICROSOFT_CLIENT_ID",
        AuthProvider::Guest => return,
    };
    ui.collapsing("Developer setup",|ui|{
        ui.label("Add this OAuth client ID to the .env file in your Xtranslate app data folder, then check again.");
        ui.monospace(key);
        if ui.button("Copy file path").clicked(){
            ui.output_mut(|o|o.copied_text=crate::config::Config::resolve_app_data_dir().join(".env").display().to_string());
        }
        if p==AuthProvider::GitHub{ui.label("Enable device flow for a public client.");}
        else {ui.label(format!("Loopback callback  http://127.0.0.1:{}/callback",auth.config.redirect_port));}
    });
    ui.add_space(10.);
    if let Some(err) = &auth.error {
        ui.colored_label(ROSE, err);
    }
    if action(ui, "Check again", true) {
        auth.config = OAuthConfig::load();
        if auth.config.enabled(p) {
            auth.start_login(rt, p, ui.ctx());
        } else {
            auth.error = Some("Client ID still missing. Check the file and try again.".into());
        }
    }
    if action(ui, "Back to options", false) {
        auth.cancel();
    }
}
fn progress(ui: &mut Ui, auth: &mut AuthState, phase: AuthPhase) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(bold("Signing in", 25.));
    });
    ui.add_space(10.);
    match phase {
        AuthPhase::Starting(p) => {
            ui.colored_label(MUTED, format!("Connecting to {}…", p.label()));
        }
        AuthPhase::WaitingBrowser(p) => {
            ui.label(bold("Continue in your browser", 18.));
            ui.colored_label(MUTED,format!("Approve the {} request, then return here. This window will update automatically.",p.label()));
        }
        AuthPhase::Exchanging(p) => {
            ui.colored_label(MUTED, format!("Checking your {} account…", p.label()));
        }
        AuthPhase::DeviceCode {
            provider,
            user_code,
            verification_uri,
            deadline,
        } => {
            ui.label(format!(
                "Copy this code and enter it on {}.",
                provider.label()
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(bold(&user_code, 22.).color(ICE));
                if ui
                    .button(if auth.copied { "Copied" } else { "Copy code" })
                    .clicked()
                {
                    ui.output_mut(|o| o.copied_text = user_code);
                    auth.copied = true;
                }
            });
            let secs = deadline
                .saturating_duration_since(std::time::Instant::now())
                .as_secs();
            ui.colored_label(
                MUTED,
                format!("Code expires in {}:{:02}", secs / 60, secs % 60),
            );
            if action(ui, "Open GitHub", true) {
                auth.error = open_browser(&verification_uri)
                    .err()
                    .map(|_| "Open github.com/login/device in your browser.".into());
            }
        }
        _ => {}
    }
    if let Some(err) = &auth.error {
        ui.colored_label(ROSE, err);
    }
    ui.add_space(10.);
    if action(ui, "Cancel sign-in", false) {
        auth.cancel();
    }
}

pub fn draw_account_badge(auth: &mut AuthState, ui: &mut Ui, wide: bool) -> bool {
    let Some(session) = auth.session.as_ref() else {
        return false;
    };
    let guest = session.is_guest;
    let mut sign_out = false;
    let mut login = false;
    ui.menu_button(if wide && guest { "Guest" } else { "Account" }, |ui| {
        ui.set_max_width(246.);
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.label(bold(&session.name, 16.));
            if !guest {
                ui.colored_label(MUTED, session.provider.label());
                if let Some(email) = &session.email {
                    ui.label(email);
                }
            }
            ui.separator();
            if guest && ui.button("Sign in").clicked() {
                login = true;
                ui.close_menu();
            }
            if ui
                .button(if guest {
                    "Leave guest mode"
                } else {
                    "Sign out"
                })
                .clicked()
            {
                sign_out = true;
                ui.close_menu();
            }
            ui.label(
                RichText::new("Settings and your Gemini key stay on this PC.")
                    .size(13.)
                    .color(MUTED),
            );
        });
    });
    if login {
        auth.open_sign_in();
    }
    if sign_out {
        auth.sign_out();
    }
    sign_out && auth.session.is_none()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{AuthPhase, AuthProvider, AuthSession, AuthState};

    #[test]
    fn login_screen_and_account_badge_render_without_overflow() {
        let ctx = Context::default();
        install(&ctx);
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut auth = AuthState {
            error: Some("Missing CLIENT_ID".into()),
            phase: AuthPhase::DeviceCode {
                provider: AuthProvider::GitHub,
                user_code: "ABCD-1234".into(),
                deadline: std::time::Instant::now(),
                verification_uri: "https://github.com/login/device".into(),
            },
            ..Default::default()
        };
        let mut logo = None;
        for width in [460., 849., 850., 1060., 1920.] {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, 620.));
            for phase in [
                AuthPhase::Idle,
                AuthPhase::Setup(AuthProvider::Google),
                AuthPhase::WaitingBrowser(AuthProvider::Microsoft),
                AuthPhase::Exchanging(AuthProvider::Google),
                auth.phase.clone(),
            ] {
                auth.phase = phase;
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(rect),
                        ..Default::default()
                    },
                    |ctx| {
                        draw_login_screen(&mut auth, &rt, ctx, &mut logo);
                    },
                );
            }
        }

        let mut guest_auth = AuthState {
            session: Some(AuthSession::guest()),
            show_login: false,
            ..Default::default()
        };
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1060., 700.));
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        assert!(!draw_account_badge(&mut guest_auth, ui, true));
                    });
                });
            },
        );
    }

    #[test]
    fn guest_button_opens_home_on_small_and_wide_windows() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        for size in [vec2(460., 620.), vec2(1060., 700.), vec2(1920., 1080.)] {
            let ctx = Context::default();
            install(&ctx);
            let mut logo = None;
            let mut auth = AuthState {
                session_path: dir.path().join("guest.json"),
                ..Default::default()
            };
            let mut frame = |events: Vec<Event>| {
                ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        events,
                        ..Default::default()
                    },
                    |ctx| draw_login_screen(&mut auth, &rt, ctx, &mut logo),
                )
            };
            let out = frame(vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Text(t) if t.galley.text() == "Continue as guest" => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .expect("guest button");
            assert!(pos.x < size.x && pos.y < size.y);
            for pressed in [true, false] {
                frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            assert!(!auth.needs_gate());
            assert!(auth.session.unwrap().is_guest);
        }
    }
}
