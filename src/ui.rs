#[cfg(target_os = "android")]
use eframe::egui;
use egui::{Color32, RichText};

pub const BG: Color32 = Color32::from_rgb(16, 18, 20);
pub const PANEL: Color32 = Color32::from_rgb(32, 36, 40);
pub const EDGE: Color32 = Color32::from_rgb(65, 73, 80);
pub const CYAN: Color32 = Color32::from_rgb(133, 226, 235);
pub const MUTED: Color32 = Color32::from_rgb(180, 186, 192);

#[cfg(target_os = "android")]
pub const TEXT: Color32 = Color32::from_rgb(241, 244, 246);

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
    RichText::new(title)
        .size(size)
        .strong()
        .family(egui::FontFamily::Name("Manrope Bold".into()))
}

pub fn touch_scroll(ui: &mut egui::Ui, salt: u8, contents: impl FnOnce(&mut egui::Ui)) {
    // Track drags from the entire viewport, including touches that begin on buttons.
    let id = ui.make_persistent_id(egui::Id::new(salt));
    let velocity_id = id.with("touch-velocity");
    let viewport = ui.available_rect_before_wrap();
    let (pressed, down, dragging, delta, speed, dt) = ui.input(|input| {
        let pointer = &input.pointer;
        (
            pointer.any_pressed(),
            pointer.primary_down(),
            pointer.is_decidedly_dragging()
                && pointer.press_origin().is_some_and(|p| viewport.contains(p)),
            pointer.delta().y,
            pointer.velocity().y,
            input.stable_dt.clamp(0.0, 0.05),
        )
    });
    let mut velocity = ui
        .ctx()
        .data(|data| data.get_temp::<f32>(velocity_id))
        .unwrap_or_default();
    let movement = if down {
        if dragging {
            velocity = speed.clamp(-3500.0, 3500.0);
            delta * 1.12
        } else {
            velocity = 0.0;
            0.0
        }
    } else if !pressed && velocity.abs() > 20.0 {
        velocity *= (-5.2 * dt).exp();
        ui.ctx().request_repaint();
        velocity * dt
    } else {
        velocity = 0.0;
        0.0
    };
    ui.ctx()
        .data_mut(|data| data.insert_temp(velocity_id, velocity));
    let mut area = egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt(salt)
        .drag_to_scroll(false);
    if movement != 0.0 {
        let offset =
            egui::scroll_area::State::load(ui.ctx(), id).map_or(0.0, |state| state.offset.y);
        area = area.vertical_scroll_offset((offset - movement).max(0.0));
    }
    area.show(ui, contents);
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
    action_control(ui, title, enabled, primary, None)
}

fn action_control(
    ui: &mut egui::Ui,
    title: &str,
    enabled: bool,
    primary: bool,
    icon: Option<Icon>,
) -> egui::Response {
    let enabled = enabled && ui.is_enabled();
    let width = ui.available_width();
    let left = if icon.is_some() { 54.0 } else { 16.0 };
    let horizontal_inset = left + 16.0;
    let label = if primary {
        heading(title, 14.0)
    } else {
        RichText::new(title).size(14.0)
    };
    let label = egui::WidgetText::from(label).into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        (width - horizontal_inset).max(1.0),
        egui::TextStyle::Button,
    );
    let height = (label.size().y + 22.0).max(49.0);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, height),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, title));
    let color = if !enabled {
        MUTED.gamma_multiply(0.7)
    } else if primary {
        CYAN
    } else {
        Color32::from_rgb(236, 241, 244)
    };
    let (top, bottom, rim) = if primary && enabled {
        (
            Color32::from_rgb(48, 71, 79),
            Color32::from_rgb(25, 40, 46),
            Color32::from_rgb(79, 116, 128),
        )
    } else {
        (
            Color32::from_rgb(45, 51, 56),
            Color32::from_rgb(29, 32, 36),
            EDGE,
        )
    };
    bevel(ui, rect, 15, top, bottom, rim, &response);
    if let Some(icon) = icon {
        let center = egui::pos2(rect.left() + 27.0, rect.center().y);
        let badge = egui::Rect::from_center_size(center, egui::Vec2::splat(29.0));
        ui.painter().add(gradient(badge, 14.5, BG, PANEL));
        draw_icon(ui.painter(), icon, center, color);
    }
    let position = egui::pos2(rect.left() + left, rect.center().y - label.size().y / 2.0);
    let clip = ui
        .clip_rect()
        .intersect(rect.shrink2(egui::vec2(12.0, 5.0)));
    ui.painter()
        .with_clip_rect(clip)
        .galley_with_override_text_color(position, label, color);
    response
}

fn bevel(
    ui: &egui::Ui,
    rect: egui::Rect,
    radius: u8,
    top: Color32,
    bottom: Color32,
    edge: Color32,
    response: &egui::Response,
) {
    let painter = ui.painter();
    let tone = if response.is_pointer_button_down_on() {
        0.76
    } else if response.hovered() {
        1.10
    } else {
        1.0
    };
    painter.add(
        egui::Shadow {
            offset: [0, 2],
            blur: 5,
            spread: 0,
            color: Color32::from_black_alpha(72),
        }
        .as_shape(rect, radius),
    );
    painter.add(gradient(
        rect,
        f32::from(radius),
        top.gamma_multiply(tone),
        bottom,
    ));
    let edge = if response.has_focus() { CYAN } else { edge };
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
}

pub fn options<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    value: &mut T,
    items: &[(&str, T)],
    max_columns: usize,
) {
    let gap = 5.0;
    let width = ui.available_width();
    let columns = ((width + gap) / 62.0).floor().max(1.0) as usize;
    let columns = columns.min(max_columns);
    let cell = (width - gap * (columns - 1) as f32) / columns as f32;
    for chunk in items.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &(title, option) in chunk {
                if option_control(ui, title, *value == option, cell).clicked() {
                    *value = option;
                }
            }
        });
    }
}

fn option_control(ui: &mut egui::Ui, title: &str, selected: bool, width: f32) -> egui::Response {
    let label = egui::WidgetText::from(heading(title, 12.0)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (width - 12.0).max(1.0),
        egui::TextStyle::Button,
    );
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 44.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            title,
        )
    });
    let (top, bottom, edge) = if selected {
        (
            Color32::from_rgb(42, 66, 76),
            Color32::from_rgb(22, 38, 46),
            Color32::from_rgb(84, 138, 150),
        )
    } else {
        (PANEL, BG, EDGE)
    };
    bevel(ui, rect, 11, top, bottom, edge, &response);
    let p = rect.center() - label.size() / 2.0;
    ui.painter()
        .with_clip_rect(ui.clip_rect().intersect(rect.shrink(3.0)))
        .galley_with_override_text_color(p, label, if selected { CYAN } else { MUTED });
    response
}

#[cfg(target_os = "android")]
pub fn overlay_indicator(ui: &mut egui::Ui, measurement: Option<crate::overlay::Measurement>) {
    use crate::overlay::Measurement;
    let active = matches!(measurement, Some(Measurement::Game(_)));
    let number = match measurement {
        Some(Measurement::Game(value) | Measurement::Interface(value)) => format!("{value:.0}"),
        _ => "—".into(),
    };
    let source = match measurement {
        Some(Measurement::Game(_)) => "FPS do jogo",
        Some(Measurement::Interface(_)) => "FPS da interface",
        Some(Measurement::Waiting) => "Abra o jogo",
        Some(Measurement::Unavailable) => "Sem dados",
        None => "Desligado",
    };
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
            number,
            egui::FontId::proportional(26.0),
            TEXT,
        );
        painter.text(
            center + egui::vec2(0.0, 14.0),
            egui::Align2::CENTER_CENTER,
            source,
            egui::FontId::proportional(12.0),
            if active { CYAN } else { MUTED },
        );
    });
}

#[derive(Clone, Copy)]
#[cfg_attr(test, allow(dead_code))]
pub enum Icon {
    Play,
    Link,
    Computer,
    Dial,
    Layers,
    Sliders,
    Grid,
}

#[cfg(target_os = "android")]
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    title: &str,
    enabled: bool,
    primary: bool,
) -> egui::Response {
    action_control(ui, title, enabled, primary, Some(icon))
}

pub fn draw_icon(painter: &egui::Painter, icon: Icon, center: egui::Pos2, color: Color32) {
    let stroke = egui::Stroke::new(1.55, color);
    let point = |x, y| center + egui::vec2(x, y);
    match icon {
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![point(-4.0, -7.0), point(7.0, 0.0), point(-4.0, 7.0)],
                color,
                egui::Stroke::NONE,
            ));
        }
        Icon::Link => {
            for x in [-4.0, 4.0] {
                painter.rect_stroke(
                    egui::Rect::from_center_size(point(x, 0.0), egui::vec2(10.0, 8.0)),
                    4,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            painter.line_segment([point(-3.0, 0.0), point(3.0, 0.0)], stroke);
        }
        Icon::Computer => {
            painter.rect_stroke(
                egui::Rect::from_center_size(point(0.0, -2.0), egui::vec2(16.0, 12.0)),
                3,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([point(0.0, 4.0), point(0.0, 7.0)], stroke);
            painter.line_segment([point(-4.0, 7.0), point(4.0, 7.0)], stroke);
        }
        Icon::Dial => {
            painter.circle_stroke(center, 8.0, stroke);
            painter.line_segment([point(0.0, 1.0), point(4.5, -3.5)], stroke);
            painter.circle_filled(point(0.0, 1.0), 1.8, color);
        }
        Icon::Layers => {
            let diamond = [
                point(0.0, -8.0),
                point(9.0, -2.0),
                point(0.0, 4.0),
                point(-9.0, -2.0),
                point(0.0, -8.0),
            ];
            painter.add(egui::Shape::line(diamond.to_vec(), stroke));
            painter.add(egui::Shape::line(
                vec![point(-8.0, 3.0), point(0.0, 8.0), point(8.0, 3.0)],
                stroke,
            ));
        }
        Icon::Sliders => {
            for (x, y) in [(-6.0, -2.0), (0.0, 4.0), (6.0, 0.0)] {
                painter.line_segment([point(x, -8.0), point(x, 8.0)], stroke);
                painter.circle_filled(point(x, y), 2.4, color);
            }
        }
        Icon::Grid => {
            for (x, y) in [(-4.5, -4.5), (4.5, -4.5), (-4.5, 4.5), (4.5, 4.5)] {
                painter.rect_stroke(
                    egui::Rect::from_center_size(point(x, y), egui::Vec2::splat(6.5)),
                    2,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
}

pub fn tab(
    ui: &mut egui::Ui,
    title: &str,
    icon: Icon,
    width: f32,
    selected: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 56.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            title,
        )
    });
    let color = if selected { CYAN } else { MUTED };
    let center = egui::pos2(rect.center().x, rect.top() + 18.0);
    let badge = egui::Rect::from_center_size(center, egui::Vec2::splat(32.0));
    if selected {
        bevel(
            ui,
            badge,
            16,
            Color32::from_rgb(52, 77, 87),
            Color32::from_rgb(27, 47, 54),
            EDGE,
            &response,
        );
    } else {
        ui.painter().add(gradient(badge, 16.0, PANEL, BG));
    }
    draw_icon(ui.painter(), icon, center, color);
    let label = egui::WidgetText::from(RichText::new(title).size(11.0)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (width - 4.0).max(1.0),
        egui::TextStyle::Button,
    );
    let pos = egui::pos2(rect.center().x - label.size().x / 2.0, rect.top() + 38.0);
    ui.painter()
        .with_clip_rect(ui.clip_rect().intersect(rect))
        .galley_with_override_text_color(pos, label, color);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fit_phone_and_tablet_widths_with_long_content() {
        for width in [220.0, 280.0, 320.0, 390.0, 720.0, 1024.0] {
            let ctx = egui::Context::default();
            install_fonts(&ctx);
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

    #[test]
    fn icons_labels_and_options_stay_inside_their_controls() {
        let action_title = "Conectar pelo computador com um código de sessão";
        for width in [220.0, 280.0, 320.0, 390.0, 600.0] {
            let ctx = egui::Context::default();
            install_fonts(&ctx);
            let mut action_rect = egui::Rect::NOTHING;
            let mut tab_rect = egui::Rect::NOTHING;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 650.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        column(ui, 600.0, |ui| {
                            card(ui, "Conexão", |ui| {
                                action_rect =
                                    action_control(ui, action_title, true, true, Some(Icon::Link))
                                        .rect;
                                options(
                                    ui,
                                    &mut 0,
                                    &[
                                        ("Padrão", 0),
                                        ("30", 1),
                                        ("45", 2),
                                        ("60", 3),
                                        ("90", 4),
                                        ("120", 5),
                                    ],
                                    3,
                                );
                            });
                            let cell = ui.available_width() / 4.0;
                            tab_rect = tab(ui, "Monitor", Icon::Dial, cell, true).rect;
                        });
                    });
                },
            );
            let mut count = 0;
            for shape in output.shapes {
                let egui::Shape::Text(text) = shape.shape else {
                    continue;
                };
                match text.galley.text() {
                    title if title == action_title => {
                        assert!(text.pos.x >= action_rect.left() + 54.0);
                        assert!(text.pos.x + text.galley.size().x <= action_rect.right() - 15.0);
                        assert!(text.pos.y + text.galley.size().y <= action_rect.bottom() - 10.0);
                        count += 1;
                    }
                    "Monitor" => {
                        assert!(text.pos.y >= tab_rect.top() + 36.0);
                        assert!(text.pos.x >= tab_rect.left());
                        assert!(text.pos.x + text.galley.size().x <= tab_rect.right());
                        count += 1;
                    }
                    _ => {}
                }
            }
            assert_eq!(count, 2);
        }
    }

    #[test]
    fn swiping_over_a_button_moves_the_page_without_activating_it() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let mut top = 0.0;
        let mut clicked = false;
        let start = egui::pos2(120.0, 35.0);
        let end = egui::pos2(120.0, 10.0);
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut frame = |time, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(280.0, 300.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        touch_scroll(ui, 7, |ui| {
                            let response = button(ui, "Abrir jogo", true, false);
                            top = response.rect.top();
                            clicked |= response.clicked();
                            ui.add_space(800.0);
                        });
                    });
                },
            );
            top
        };
        let initial = frame(0.0, vec![]);
        frame(
            0.02,
            vec![egui::Event::PointerMoved(start), press(start, true)],
        );
        let moved = frame(0.04, vec![egui::Event::PointerMoved(end)]);
        frame(0.06, vec![press(end, false)]);
        assert!(moved < initial - 20.0);
        assert!(!clicked);
    }
}
