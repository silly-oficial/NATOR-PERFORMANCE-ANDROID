#[cfg(target_os = "android")]
use eframe::egui;
use egui::{Color32, RichText};

pub const BG: Color32 = Color32::from_rgb(12, 16, 22);
pub const PANEL: Color32 = Color32::from_rgb(26, 34, 44);
pub const EDGE: Color32 = Color32::from_rgb(52, 69, 86);
pub const CYAN: Color32 = Color32::from_rgb(119, 228, 247);
pub const MUTED: Color32 = Color32::from_rgb(171, 192, 208);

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
    surface(ui, title, PANEL, EDGE, draw);
}

#[cfg(target_os = "android")]
pub fn spotlight(ui: &mut egui::Ui, title: &str, draw: impl FnOnce(&mut egui::Ui)) {
    surface(
        ui,
        title,
        Color32::from_rgb(19, 43, 55),
        Color32::from_rgb(53, 104, 123),
        draw,
    );
}

fn surface(
    ui: &mut egui::Ui,
    title: &str,
    fill: Color32,
    border: Color32,
    draw: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(20)
        .inner_margin(14)
        .shadow(egui::Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(85),
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).size(17.0).strong());
            ui.add_space(2.0);
            draw(ui);
        });
}

pub fn button(ui: &mut egui::Ui, title: &str, enabled: bool, primary: bool) -> egui::Response {
    let text = if primary {
        RichText::new(title).strong().color(BG)
    } else {
        RichText::new(title)
    };
    let mut button = egui::Button::new(text)
        .wrap()
        .min_size(egui::vec2(ui.available_width(), 44.0));
    if primary {
        button = button
            .fill(CYAN)
            .stroke(egui::Stroke::NONE)
            .corner_radius(13);
    }
    ui.add_enabled(enabled, button)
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
