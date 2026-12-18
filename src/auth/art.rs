//! Vector art for the welcome screen, drawn at the current display scale.
use super::AuthProvider;
use crate::design::*;
use eframe::egui::*;

fn tint(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0., 1.)) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
pub(super) fn hero(ui: &Ui, r: Rect) {
    let p = ui.painter().with_clip_rect(r);
    let at = |x: f32, y: f32| r.min + vec2(x * r.width(), y * r.height());
    let mut mesh = Mesh::default();
    const N: u32 = 44;
    for row in 0..=N {
        for col in 0..=N {
            let x = col as f32 / N as f32;
            let y = row as f32 / N as f32;
            let glow = |cx: f32, cy: f32, width: f32| {
                (-((x - cx).powi(2) + (y - cy).powi(2)) * width).exp()
            };
            let c = tint(
                Color32::from_rgb(19, 21, 33),
                Color32::from_rgb(108, 35, 67),
                glow(0.15, 0.46, 7.),
            );
            let c = tint(c, Color32::from_rgb(52, 51, 118), glow(0.97, 0.27, 6.));
            mesh.colored_vertex(at(x, y), c);
            if row < N && col < N {
                let a = row * (N + 1) + col;
                mesh.add_triangle(a, a + 1, a + N + 1);
                mesh.add_triangle(a + 1, a + N + 2, a + N + 1);
            }
        }
    }
    p.add(mesh);
    for i in 0..32 {
        for j in 0..23 {
            let q = at(i as f32 / 31., 0.122 + j as f32 * 0.026);
            p.circle_filled(q, 0.85, Color32::from_white_alpha(24));
        }
    }
    // Two overlapping envelopes trace each side of the conversation.
    for strand in 0..22 {
        let k = strand as f32 / 21.;
        let points = (0..=160)
            .map(|i| {
                let x = i as f32 / 160.;
                let y = 0.422
                    + (x * 10. + k * 2.).sin() * (x * std::f32::consts::PI).sin() * 0.096
                    + (k - 0.5) * 0.067;
                at(x, y)
            })
            .collect();
        p.add(Shape::line(
            points,
            Stroke::new(0.85_f32, Color32::from_rgba_unmultiplied(206, 145, 255, 34)),
        ));
    }
    for i in 0..85 {
        let x = i as f32 / 84.;
        let pulse = |a: f32| (-((x - a) * 10.).powi(2)).exp();
        let amp =
            0.156 * pulse(0.29) + 0.075 * pulse(0.46) + 0.139 * pulse(0.65) + 0.043 * pulse(0.82);
        let h = 0.005 + amp * (0.44 + 0.56 * (x * 67. + 0.72).sin().abs());
        let color = tint(
            Color32::from_rgb(255, 91, 117),
            Color32::from_rgb(255, 190, 162),
            x * 2.3,
        );
        let color = tint(color, Color32::from_rgb(151, 145, 255), (x - 0.39) * 3.);
        let color = tint(color, ICE, (x - 0.7) * 3.);
        p.line_segment(
            [at(x, 0.424 - h), at(x, 0.424 + h)],
            Stroke::new(3_f32, color),
        );
    }
    for (x, y, label, accent) in [(0.27, 0.203, "Hello!", ROSE), (0.717, 0.632, "¡Hola!", ICE)] {
        let center = at(x, y);
        let bubble = Rect::from_center_size(center, vec2(114., 44.));
        p.rect(
            bubble,
            16.,
            Color32::from_rgb(33, 32, 49),
            Stroke::new(1_f32, accent.gamma_multiply(0.52)),
        );
        p.circle_filled(center - vec2(37., 0.), 4., accent);
        p.text(
            center + vec2(8., -1.),
            Align2::CENTER_CENTER,
            label,
            FontId::new(19., FontFamily::Name("semibold".into())),
            TEXT,
        );
    }
}

pub(super) fn mark(p: &Painter, c: Pos2, provider: AuthProvider, bg: Color32) {
    let pt = |x: f32, y: f32| c + vec2(x, y);
    match provider {
        AuthProvider::Microsoft => {
            for (i, color) in [0xF25022u32, 0x7FBA00, 0x00A4EF, 0xFFB900]
                .iter()
                .enumerate()
            {
                let color =
                    Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, *color as u8);
                p.rect_filled(
                    Rect::from_center_size(
                        pt(
                            if i % 2 == 0 { -5. } else { 5. },
                            if i < 2 { -5. } else { 5. },
                        ),
                        vec2(9., 9.),
                    ),
                    0.,
                    color,
                );
            }
        }
        AuthProvider::Google => {
            let blue = Color32::from_rgb(66, 133, 244);
            for (start, end, color) in [
                (0., 48., blue),
                (48., 144., Color32::from_rgb(52, 168, 83)),
                (144., 212., Color32::from_rgb(251, 188, 5)),
                (212., 316., Color32::from_rgb(234, 67, 53)),
            ] {
                let points = (0..=20)
                    .map(|i| {
                        let angle = (start + (end - start) * i as f32 / 20.).to_radians();
                        pt(8. * angle.cos(), 8. * angle.sin())
                    })
                    .collect();
                p.add(Shape::line(points, Stroke::new(4_f32, color)));
            }
            p.rect_filled(Rect::from_min_size(pt(0., -1.6), vec2(10., 3.6)), 0., blue);
        }
        AuthProvider::GitHub => {
            p.circle_filled(c, 10.5, TEXT);
            for side in [-1., 1.] {
                p.add(Shape::convex_polygon(
                    vec![pt(side * 6., -2.), pt(side * 5.5, -7.), pt(side * 1., -4.)],
                    bg,
                    Stroke::NONE,
                ));
            }
            p.rect_filled(Rect::from_center_size(pt(0., 0.), vec2(13.5, 10.5)), 5., bg);
            p.rect_filled(Rect::from_center_size(pt(0., 8.), vec2(5.8, 9.)), 2., bg);
            p.add(Shape::line(
                vec![pt(-2., 7.), pt(-5., 7.), pt(-7., 4.)],
                Stroke::new(1.45_f32, bg),
            ));
        }
        AuthProvider::Guest => {
            p.circle_stroke(pt(0., -4.), 3.6, Stroke::new(1.7_f32, TEXT));
            let arc = (0..=20)
                .map(|i| {
                    let t = std::f32::consts::PI * i as f32 / 20.;
                    pt(7. * t.cos(), 8. - 6. * t.sin())
                })
                .collect();
            p.add(Shape::line(arc, Stroke::new(1.7_f32, TEXT)));
        }
    }
}
