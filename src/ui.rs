#[cfg(target_os = "android")]
use eframe::egui;
use egui::{Color32, RichText};

pub const BG: Color32 = Color32::from_rgb(16, 17, 19);
pub const PANEL: Color32 = Color32::from_rgb(35, 38, 41);
pub const EDGE: Color32 = Color32::from_rgb(65, 69, 74);
pub const CYAN: Color32 = Color32::from_rgb(133, 226, 235);
pub const MUTED: Color32 = Color32::from_rgb(180, 186, 192);

#[cfg(target_os = "android")]
pub const TEXT: Color32 = Color32::from_rgb(241, 244, 246);

#[cfg(target_os = "android")]
pub fn install_fonts(ctx: &egui::Context) {
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Manrope".into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/Manrope-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Manrope Bold".into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/Manrope-Bold.ttf"
        ))),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "Manrope".into());
    fonts.families.insert(
        egui::FontFamily::Name("Manrope Bold".into()),
        vec!["Manrope Bold".into(), "Manrope".into()],
    );
    ctx.set_fonts(fonts);
}

pub fn heading(title: &str, size: f32) -> RichText {
    let text = RichText::new(title).size(size).strong();
    #[cfg(target_os = "android")]
    let text = text.family(egui::FontFamily::Name("Manrope Bold".into()));
    text
}

#[cfg(target_os = "android")]
pub fn power_emblem(ui: &mut egui::Ui) {
    let size = ui.available_width().min(145.0);
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
    let center = rect.center();
    let radius = size * 0.32;
    let painter = ui.painter();
    for index in (0..12).rev() {
        let falloff = 1.0 - index as f32 / 12.0;
        painter.circle_filled(
            center,
            radius + index as f32 * 3.0,
            Color32::from_rgba_unmultiplied(58, 187, 231, (falloff * 8.0) as u8),
        );
    }
    painter.add(
        egui::Shadow {
            offset: [3, 6],
            blur: 17,
            spread: 3,
            color: Color32::from_black_alpha(185),
        }
        .as_shape(
            egui::Rect::from_center_size(center, egui::Vec2::splat(2.0 * radius)),
            radius as u8,
        ),
    );
    painter.add(gradient(
        egui::Rect::from_center_size(center, egui::Vec2::splat(2.0 * radius)),
        radius,
        Color32::from_rgb(55, 63, 69),
        Color32::from_rgb(18, 21, 23),
    ));
    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(1.0, Color32::from_rgb(70, 82, 88)),
    );
    let arc = (0..38)
        .map(|step| {
            let angle = -0.95 + step as f32 * 5.04 / 37.0;
            center + egui::Vec2::angled(angle) * (radius * 0.32)
        })
        .collect();
    painter.add(egui::Shape::line(arc, egui::Stroke::new(2.6, CYAN)));
    painter.line_segment(
        [
            center - egui::vec2(0.0, 19.0),
            center - egui::vec2(0.0, 3.0),
        ],
        egui::Stroke::new(2.6, CYAN),
    );
}

pub fn column(ui: &mut egui::Ui, max_width: f32, draw: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width().min(max_width);
    let offset = ((ui.available_width() - width) / 2.0).max(0.0);
    let mut rect = ui.available_rect_before_wrap();
    rect.min.x += offset;
    rect.max.x = rect.min.x + width;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_width(width);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            draw(ui);
        },
    );
}

pub fn card(ui: &mut egui::Ui, title: &str, draw: impl FnOnce(&mut egui::Ui)) {
    surface(
        ui,
        title,
        Color32::from_rgb(43, 46, 50),
        Color32::from_rgb(27, 29, 32),
        draw,
    );
}

#[cfg(target_os = "android")]
pub fn spotlight(ui: &mut egui::Ui, title: &str, draw: impl FnOnce(&mut egui::Ui)) {
    surface(
        ui,
        title,
        Color32::from_rgb(41, 51, 57),
        Color32::from_rgb(23, 26, 29),
        draw,
    );
}

fn surface(
    ui: &mut egui::Ui,
    title: &str,
    top: Color32,
    bottom: Color32,
    draw: impl FnOnce(&mut egui::Ui),
) {
    let painter = ui.painter().clone();
    let shadow = painter.add(egui::Shape::Noop);
    let background = painter.add(egui::Shape::Noop);
    let rim = painter.add(egui::Shape::Noop);
    let card = egui::Frame::new().inner_margin(16).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(heading(title, 17.0));
        ui.add_space(3.0);
        draw(ui);
    });
    let rect = card.response.rect;
    painter.set(
        shadow,
        egui::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(100),
        }
        .as_shape(rect, 23),
    );
    painter.set(background, gradient(rect, 23.0, top, bottom));
    painter.set(
        rim,
        egui::Shape::rect_stroke(
            rect,
            23,
            egui::Stroke::new(1.0, EDGE.gamma_multiply(0.65)),
            egui::StrokeKind::Inside,
        ),
    );
}

pub fn gradient(rect: egui::Rect, radius: f32, top: Color32, bottom: Color32) -> egui::Shape {
    let radius = radius.min(rect.width().min(rect.height()) / 2.0).max(0.0);
    let mut mesh = egui::Mesh::default();
    let center = rect.center();
    let blend = |y: f32| {
        let t = ((y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        egui::lerp(egui::Rgba::from(top)..=egui::Rgba::from(bottom), t).into()
    };
    mesh.colored_vertex(center, blend(center.y));
    for (index, corner) in [
        rect.right_bottom() + egui::vec2(-radius, -radius),
        rect.left_bottom() + egui::vec2(radius, -radius),
        rect.left_top() + egui::vec2(radius, radius),
        rect.right_top() + egui::vec2(-radius, radius),
    ]
    .into_iter()
    .enumerate()
    {
        for step in 0..=8 {
            let angle = (index as f32 + step as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
            let point = corner + egui::Vec2::angled(angle) * radius;
            mesh.colored_vertex(point, blend(point.y));
        }
    }
    let last = mesh.vertices.len() as u32 - 1;
    for index in 1..last {
        mesh.add_triangle(0, index, index + 1);
    }
    mesh.add_triangle(0, last, 1);
    egui::Shape::mesh(mesh)
}

pub fn button(ui: &mut egui::Ui, title: &str, enabled: bool, primary: bool) -> egui::Response {
    let painter = ui.painter().clone();
    let base = painter.add(egui::Shape::Noop);
    let rim = painter.add(egui::Shape::Noop);
    let text = if primary {
        heading(title, 14.0).color(if enabled { CYAN } else { MUTED })
    } else {
        RichText::new(title)
    };
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(text)
            .frame(false)
            .wrap()
            .min_size(egui::vec2(ui.available_width(), 44.0)),
    );
    let (top, bottom, edge) = if primary && enabled {
        (
            Color32::from_rgb(42, 67, 75),
            Color32::from_rgb(24, 41, 47),
            Color32::from_rgb(70, 104, 114),
        )
    } else {
        (PANEL, BG, EDGE)
    };
    let top = top.gamma_multiply(if response.is_pointer_button_down_on() {
        0.8
    } else {
        1.0
    });
    painter.set(base, gradient(response.rect, 15.0, top, bottom));
    painter.set(
        rim,
        egui::Shape::rect_stroke(
            response.rect,
            15,
            egui::Stroke::new(1.0, edge),
            egui::StrokeKind::Inside,
        ),
    );
    response
}

#[cfg(target_os = "android")]
pub fn overlay_indicator(ui: &mut egui::Ui, active: bool) {
    let size = ui.available_width().min(156.0);
    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
        let center = rect.center();
        let radius = size * 0.39;
        let painter = ui.painter();
        painter.circle_filled(
            center + egui::vec2(1.0, 4.0),
            radius + 9.0,
            Color32::from_black_alpha(56),
        );
        painter.circle_stroke(center, radius + 4.0, egui::Stroke::new(7.0, BG));
        painter.add(gradient(
            egui::Rect::from_center_size(center, egui::Vec2::splat(radius * 1.7)),
            radius,
            PANEL,
            BG,
        ));
        if active {
            for step in 0..40 {
                let position = |index: u32| {
                    let angle =
                        -std::f32::consts::FRAC_PI_2 + index as f32 / 40.0 * std::f32::consts::TAU;
                    center + egui::Vec2::angled(angle) * (radius + 4.0)
                };
                let color = egui::lerp(
                    egui::Rgba::from(Color32::from_rgb(52, 172, 236))..=egui::Rgba::from(CYAN),
                    step as f32 / 39.0,
                );
                painter.line_segment(
                    [position(step), position(step + 1)],
                    egui::Stroke::new(5.0, Color32::from(color)),
                );
            }
        }
        painter.text(
            center - egui::vec2(0.0, 9.0),
            egui::Align2::CENTER_CENTER,
            "FPS",
            egui::FontId::proportional(21.0),
            TEXT,
        );
        painter.text(
            center + egui::vec2(0.0, 14.0),
            egui::Align2::CENTER_CENTER,
            if active { "Ligado" } else { "Desligado" },
            egui::FontId::proportional(12.0),
            if active { CYAN } else { MUTED },
        );
    });
}

#[cfg(target_os = "android")]
#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Link,
    Computer,
    Gauge,
    Bolt,
}

#[cfg(target_os = "android")]
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    title: &str,
    enabled: bool,
    primary: bool,
) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 35.0;
        let response = button(ui, title, enabled, primary);
        let center = egui::pos2(response.rect.left() + 19.0, response.rect.center().y);
        let color = if primary && enabled { CYAN } else { MUTED };
        let painter = ui.painter();
        let stroke = egui::Stroke::new(1.5, color);
        let path = |points: &[(f32, f32)]| {
            painter.add(egui::Shape::line(
                points
                    .iter()
                    .map(|&(x, y)| center + egui::vec2(x, y))
                    .collect(),
                stroke,
            ));
        };
        match icon {
            Icon::Play => path(&[(-4.0, -7.0), (7.0, 0.0), (-4.0, 7.0), (-4.0, -7.0)]),
            Icon::Link => {
                path(&[
                    (-1.0, -4.0),
                    (3.0, -8.0),
                    (7.0, -8.0),
                    (9.0, -5.0),
                    (9.0, -2.0),
                    (4.0, 3.0),
                ]);
                path(&[
                    (1.0, 4.0),
                    (-3.0, 8.0),
                    (-7.0, 8.0),
                    (-9.0, 5.0),
                    (-9.0, 2.0),
                    (-4.0, -3.0),
                ]);
                path(&[(-3.0, 3.0), (3.0, -3.0)]);
            }
            Icon::Computer => {
                painter.rect_stroke(
                    egui::Rect::from_center_size(
                        center - egui::vec2(0.0, 2.0),
                        egui::vec2(16.0, 12.0),
                    ),
                    2,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                path(&[(0.0, 4.0), (0.0, 8.0)]);
                path(&[(-4.0, 8.0), (4.0, 8.0)]);
            }
            Icon::Gauge => {
                let arc = (0..=16)
                    .map(|index| {
                        let angle =
                            -std::f32::consts::PI + index as f32 / 16.0 * std::f32::consts::PI;
                        center + egui::vec2(0.0, 4.0) + egui::Vec2::angled(angle) * 8.0
                    })
                    .collect();
                painter.add(egui::Shape::line(arc, stroke));
                path(&[(0.0, 4.0), (4.0, -1.0)]);
            }
            Icon::Bolt => path(&[
                (2.0, -8.0),
                (-6.0, 1.0),
                (-1.0, 1.0),
                (-2.0, 8.0),
                (6.0, -1.0),
                (1.0, -1.0),
                (2.0, -8.0),
            ]),
        }
        response
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fit_phone_and_tablet_widths_with_long_content() {
        for width in [220.0, 280.0, 320.0, 390.0, 720.0, 1024.0] {
            let ctx = egui::Context::default();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 650.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.max_rect();
                        column(ui, 600.0, |ui| {
                            let bounds = ui.max_rect();
                            assert!(bounds.left() >= available.left());
                            assert!(bounds.right() <= available.right());
                            assert!(bounds.width() <= 600.0);
                            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                card(ui, "Diagnóstico do Android", |ui| {
                                    let responses = [
                                        ui.label(RichText::new("Estimativa de quadros apresentados pela camada do jogo. A disponibilidade depende da ROM.").color(MUTED)),
                                        ui.label("com.".to_owned() + &"a".repeat(240)),
                                        button(ui, "Restaurar configuração anterior do jogo", true, false),
                                    ];
                                    for response in responses {
                                        assert!(response.rect.left() >= bounds.left());
                                        assert!(response.rect.right() <= bounds.right() + 0.5);
                                    }
                                });
                                assert!(ui.min_rect().right() <= bounds.right() + 0.5);
                            });
                        });
                    });
                },
            );
        }
    }
}
