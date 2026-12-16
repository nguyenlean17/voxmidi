use eframe::egui;
use std::f32::consts::{PI, TAU};
use std::ops::RangeInclusive;

// Matte Bead-Blasted Aluminum Hardware Palette (Teenage Engineering OP-1 / Braun inspired)
pub const CHASSIS: egui::Color32 = egui::Color32::from_rgb(229, 228, 223); // #E5E4DF
pub const WELL: egui::Color32 = egui::Color32::from_rgb(215, 214, 208); // #D7D6D0
pub const KEY_TOP: egui::Color32 = egui::Color32::from_rgb(242, 241, 236); // #F2F1EC
pub const KEY_HOVER: egui::Color32 = egui::Color32::from_rgb(249, 248, 244);
pub const KEY_EDGE: egui::Color32 = egui::Color32::from_rgb(184, 182, 174); // #B8B6AE
pub const KEY_DARK: egui::Color32 = egui::Color32::from_rgb(34, 35, 38); // #222326
pub const KEY_DARK_HOVER: egui::Color32 = egui::Color32::from_rgb(48, 50, 55);
pub const INK: egui::Color32 = egui::Color32::from_rgb(22, 22, 24); // #161618
pub const INK_MUTED: egui::Color32 = egui::Color32::from_rgb(92, 91, 86); // #5C5B56
pub const LINE: egui::Color32 = egui::Color32::from_rgb(196, 195, 188); // #C4C3BC

// Recessed Matte-Black OLED Screen
pub const OLED_BG: egui::Color32 = egui::Color32::from_rgb(17, 18, 20); // #111214
pub const OLED_BEZEL: egui::Color32 = egui::Color32::from_rgb(40, 41, 45); // #28292D
pub const OLED_FG: egui::Color32 = egui::Color32::from_rgb(242, 241, 236); // #F2F1EC
pub const OLED_DIM: egui::Color32 = egui::Color32::from_rgb(138, 140, 146);
pub const OLED_GRID: egui::Color32 = egui::Color32::from_rgb(42, 44, 49); // #2A2C31

// 4 Functional OP-1 Hardware Encoder Accents
pub const SIGNAL_ORANGE: egui::Color32 = egui::Color32::from_rgb(255, 78, 0); // #FF4E00
pub const STEEL_BLUE: egui::Color32 = egui::Color32::from_rgb(43, 116, 228); // #2B74E4
pub const OCHRE: egui::Color32 = egui::Color32::from_rgb(214, 158, 0); // #D69E00
pub const GRAPHITE: egui::Color32 = egui::Color32::from_rgb(76, 76, 74); // #4C4C4A

pub fn setup_te_theme(ctx: &egui::Context) {
    // Load DIN-inspired Bahnschrift + Consolas system fonts when available on Windows
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(din_bytes) = std::fs::read("C:\\Windows\\Fonts\\bahnschrift.ttf") {
        fonts.font_data.insert(
            "bahnschrift".to_owned(),
            egui::FontData::from_owned(din_bytes).into(),
        );
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            fam.insert(0, "bahnschrift".to_owned());
        }
    }
    if let Ok(mono_bytes) = std::fs::read("C:\\Windows\\Fonts\\consola.ttf") {
        fonts.font_data.insert(
            "consolas".to_owned(),
            egui::FontData::from_owned(mono_bytes).into(),
        );
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            fam.insert(0, "consolas".to_owned());
        }
    }
    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = CHASSIS;
    visuals.window_fill = KEY_TOP;
    visuals.extreme_bg_color = KEY_TOP;
    visuals.faint_bg_color = WELL;
    visuals.override_text_color = Some(INK);

    visuals.widgets.noninteractive.bg_fill = WELL;
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, INK);
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, LINE);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = KEY_TOP;
    visuals.widgets.inactive.weak_bg_fill = KEY_TOP;
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, INK);
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, KEY_EDGE);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = KEY_HOVER;
    visuals.widgets.hovered.weak_bg_fill = KEY_HOVER;
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, INK);
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, INK_MUTED);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(4);

    visuals.widgets.active.bg_fill = WELL;
    visuals.widgets.active.weak_bg_fill = WELL;
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, INK);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, SIGNAL_ORANGE);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(4);

    visuals.selection.bg_fill = SIGNAL_ORANGE.gamma_multiply(0.22);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, SIGNAL_ORANGE);

    ctx.set_visuals(visuals);
}

pub fn oled_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(OLED_BG)
        .stroke(egui::Stroke::new(2.0_f32, OLED_BEZEL))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::same(12))
}

/// Subtle Teenage Engineering machined speaker dot-matrix grille (4 rows x 10 cols).
pub fn draw_speaker_grille(ui: &mut egui::Ui) {
    let cols = 10;
    let rows = 4;
    let step = 5.5_f32;
    let w = (cols as f32 - 1.0) * step + 6.0;
    let h = (rows as f32 - 1.0) * step + 6.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
    let p = ui.painter_at(rect);

    for r in 0..rows {
        for c in 0..cols {
            let cx = rect.left() + 3.0 + (c as f32) * step;
            let cy = rect.top() + 3.0 + (r as f32) * step;
            p.circle_filled(
                egui::pos2(cx, cy),
                1.45,
                egui::Color32::from_rgb(168, 166, 158),
            );
        }
    }
}

/// Tactile beveled hardware keycap with optional LED dot and 1px press travel.
pub fn hardware_key(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    orange_body: bool,
    show_led: bool,
    width: f32,
    height: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let p = ui.painter_at(rect);

    let pressed = resp.is_pointer_button_down_on();
    let hovered = resp.hovered();
    let y_shift = if pressed { 1.0_f32 } else { 0.0_f32 };

    // Recessed key slot shadow
    p.rect_filled(rect, egui::CornerRadius::same(5), LINE);

    let cap_rect = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 1.0, rect.top() + 1.0 + y_shift),
        egui::pos2(rect.right() - 1.0, rect.bottom() - (2.0 - y_shift)),
    );

    let (fill, border, text_col) = if orange_body {
        let base = if hovered {
            egui::Color32::from_rgb(255, 102, 32)
        } else {
            SIGNAL_ORANGE
        };
        (base, egui::Color32::from_rgb(198, 58, 0), KEY_TOP)
    } else if active {
        (
            if hovered { KEY_DARK_HOVER } else { KEY_DARK },
            INK,
            KEY_TOP,
        )
    } else {
        (if hovered { KEY_HOVER } else { KEY_TOP }, KEY_EDGE, INK)
    };

    p.rect_filled(cap_rect, egui::CornerRadius::same(4), fill);
    p.rect_stroke(
        cap_rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    // Subtle top specular edge highlight on light keys
    if !active && !orange_body {
        p.line_segment(
            [
                egui::pos2(cap_rect.left() + 4.0, cap_rect.top() + 1.0),
                egui::pos2(cap_rect.right() - 4.0, cap_rect.top() + 1.0),
            ],
            egui::Stroke::new(1.0_f32, egui::Color32::WHITE),
        );
    }

    if show_led {
        let led_pos = egui::pos2(cap_rect.left() + 9.0, cap_rect.center().y);
        let led_col = if active {
            SIGNAL_ORANGE
        } else {
            egui::Color32::from_rgb(160, 159, 152)
        };
        p.circle_filled(led_pos, 2.7, led_col);
    }

    let text_x = if show_led {
        cap_rect.center().x + 4.0
    } else {
        cap_rect.center().x
    };
    p.text(
        egui::pos2(text_x, cap_rect.center().y),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.5),
        text_col,
    );

    resp
}

/// Custom-painted OP-1 style circular rotary encoder with drag, scroll wheel, and double-click reset.
pub fn rotary_encoder(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    default_val: f32,
    display: &str,
    accent: egui::Color32,
) -> bool {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-5);
    let mut changed = false;

    let total_w = 84.0_f32;
    let total_h = 104.0_f32;
    let (outer, _) = ui.allocate_exact_size(egui::vec2(total_w, total_h), egui::Sense::hover());

    ui.scope_builder(egui::UiBuilder::new().max_rect(outer), |ui| {
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(label)
                    .size(10.0)
                    .strong()
                    .color(INK_MUTED),
            );
            ui.add_space(2.0);

            let dial_size = 62.0_f32;
            let (rect, resp) = ui.allocate_exact_size(
                egui::vec2(dial_size, dial_size),
                egui::Sense::click_and_drag(),
            );
            let id = ui.make_persistent_id(id_salt);
            let _ = id;

            if resp.dragged() {
                let dy = -resp.drag_delta().y;
                if dy.abs() > 0.0 {
                    let speed = if ui.input(|i| i.modifiers.shift) {
                        0.002
                    } else {
                        0.006
                    };
                    *value = (*value + dy * span * speed).clamp(min, max);
                    changed = true;
                }
            }
            if resp.hovered() {
                let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll_y.abs() > 0.1 {
                    *value = (*value + (scroll_y / 120.0) * span * 0.04).clamp(min, max);
                    changed = true;
                }
            }
            if resp.double_clicked() {
                *value = default_val.clamp(min, max);
                changed = true;
            }

            let p = ui.painter_at(rect);
            let c = rect.center();
            let norm = ((*value - min) / span).clamp(0.0, 1.0);

            // Outer recessed collar
            p.circle_filled(c, 28.0, WELL);
            p.circle_stroke(c, 28.0, egui::Stroke::new(1.0_f32, LINE));

            // Arc track (-225 deg to +45 deg = 270 deg sweep)
            let start_ang = PI * 0.75;
            let sweep = TAU * 0.75;
            let steps = 28usize;
            for i in 0..steps {
                let t0 = i as f32 / steps as f32;
                let t1 = (i + 1) as f32 / steps as f32;
                let a0 = start_ang + t0 * sweep;
                let a1 = start_ang + t1 * sweep;
                let r = 25.5;
                let col = if t1 <= norm { accent } else { KEY_EDGE };
                p.line_segment(
                    [
                        c + egui::vec2(a0.cos(), a0.sin()) * r,
                        c + egui::vec2(a1.cos(), a1.sin()) * r,
                    ],
                    egui::Stroke::new(2.4_f32, col),
                );
            }

            // Physical matte dial cap
            let cap_col = if resp.hovered() || resp.dragged() {
                KEY_HOVER
            } else {
                KEY_TOP
            };
            p.circle_filled(c, 21.0, cap_col);
            p.circle_stroke(c, 21.0, egui::Stroke::new(1.2_f32, KEY_EDGE));
            // Inner colored ring accent (classic OP-1 encoder shaft color)
            p.circle_stroke(c, 15.5, egui::Stroke::new(2.2_f32, accent));

            // Notch indicator line
            let ang = start_ang + norm * sweep;
            let p_in = c + egui::vec2(ang.cos(), ang.sin()) * 6.0;
            let p_out = c + egui::vec2(ang.cos(), ang.sin()) * 19.0;
            p.line_segment([p_in, p_out], egui::Stroke::new(2.6_f32, INK));

            ui.add_space(3.0);
            ui.label(
                egui::RichText::new(display)
                    .monospace()
                    .size(11.0)
                    .strong()
                    .color(INK),
            );
        });
    });

    changed
}
