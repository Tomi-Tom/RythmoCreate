//! Thème « outil de post-production » : graphite neutre, IBM Plex, un seul accent (ambre).
//! Le rouge est réservé à la tête de lecture.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Stroke, TextStyle, Ui, Vec2};
use std::sync::Arc;

pub const BG0: Color32 = Color32::from_rgb(0x13, 0x14, 0x17); // scène, timeline
pub const BG1: Color32 = Color32::from_rgb(0x1B, 0x1C, 0x20); // panneaux
pub const BG2: Color32 = Color32::from_rgb(0x25, 0x26, 0x2B); // contrôles
pub const BG3: Color32 = Color32::from_rgb(0x30, 0x31, 0x37); // survol
pub const LINE: Color32 = Color32::from_rgb(0x2E, 0x2F, 0x35);
pub const TEXT: Color32 = Color32::from_rgb(0xE4, 0xE4, 0xE7);
pub const TEXT2: Color32 = Color32::from_rgb(0x9A, 0x9B, 0xA3);
pub const ACCENT: Color32 = Color32::from_rgb(0xF0, 0xA0, 0x30);
pub const PLAYHEAD: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x5E);
pub const OK: Color32 = Color32::from_rgb(0x4C, 0xC3, 0x8A);

const SEMI: &str = "semibold";

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |f: &mut FontDefinitions, name: &str, data: &'static [u8]| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
    };
    add(&mut fonts, "plex", include_bytes!("../../../assets/fonts/IBMPlexSans-Regular.ttf"));
    add(&mut fonts, "plex-semibold", include_bytes!("../../../assets/fonts/IBMPlexSans-SemiBold.ttf"));
    add(&mut fonts, "plex-mono", include_bytes!("../../../assets/fonts/IBMPlexMono-Regular.ttf"));
    add(&mut fonts, "plex-mono-medium", include_bytes!("../../../assets/fonts/IBMPlexMono-Medium.ttf"));
    let fallback: Vec<String> = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "plex".into());
    fonts.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "plex-mono".into());
    let mut semi = vec!["plex-semibold".to_string()];
    semi.extend(fallback.iter().cloned());
    fonts.families.insert(FontFamily::Name(SEMI.into()), semi);
    let mut tc = vec!["plex-mono-medium".to_string()];
    tc.extend(fallback);
    fonts.families.insert(FontFamily::Name("timecode".into()), tc);
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(17.0, FontFamily::Name(SEMI.into()))),
            (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = Vec2::new(6.0, 6.0);
        s.button_padding = Vec2::new(10.0, 4.0);
        s.interact_size = Vec2::new(28.0, 24.0);
        s.slider_width = 150.0;
        s.combo_width = 160.0;
        s.window_margin = Margin::same(16);
        s.menu_margin = Margin::same(6);

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = BG1;
        v.window_fill = BG1;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(6);
        v.extreme_bg_color = BG0;
        v.faint_bg_color = BG2;
        v.text_edit_bg_color = Some(BG0);
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.slider_trailing_fill = true;
        let r = CornerRadius::same(4);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = BG1;
        w.noninteractive.weak_bg_fill = BG1;
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = r;
        w.inactive.bg_fill = BG2;
        w.inactive.weak_bg_fill = BG2;
        w.inactive.bg_stroke = Stroke::new(1.0, LINE);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = BG3;
        w.hovered.weak_bg_fill = BG3;
        w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x48, 0x49, 0x50));
        w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.hovered.corner_radius = r;
        w.active.bg_fill = ACCENT.gamma_multiply(0.7);
        w.active.weak_bg_fill = BG3;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.active.corner_radius = r;
        w.open = w.hovered;
    });
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMI.into()))
}

pub fn timecode(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("timecode".into()))
}

/// Bouton d'action principale (ambre).
pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    let b = egui::Button::new(RichText::new(text).font(semibold(13.5)).color(if enabled { BG0 } else { TEXT2 }))
        .fill(if enabled { ACCENT } else { BG2 })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4))
        .min_size(Vec2::new(0.0, 28.0));
    ui.add_enabled(enabled, b)
}

/// Section de panneau : en-tête discret + filet, contenu dense.
pub fn section<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(4.0);
    ui.label(RichText::new(title).font(semibold(12.5)).color(TEXT2));
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.left()..=r.right(), r.top() - 1.0, Stroke::new(1.0, LINE));
    ui.add_space(4.0);
    let out = add(ui);
    ui.add_space(8.0);
    out
}

pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(TEXT2).small());
}

/// Ligne « libellé … contrôle » alignée sur une colonne fixe.
pub fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(96.0, 22.0), egui::Sense::hover());
        ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, label, FontId::proportional(13.0), TEXT2);
        add(ui)
    })
    .inner
}

/// Contrôle segmenté.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    // Dans une mise en page de droite à gauche, on inverse pour garder l'ordre de lecture.
    let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
    let ordered: Vec<&(T, &str)> = if rtl { options.iter().rev().collect() } else { options.iter().collect() };
    egui::Frame::new().fill(BG0).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(5)).inner_margin(Margin::same(2)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (v, label) in ordered {
                let selected = *value == *v;
                let b = egui::Button::new(RichText::new(*label).color(if selected { TEXT } else { TEXT2 }).font(if selected { semibold(13.0) } else { FontId::proportional(13.0) }))
                    .fill(if selected { BG3 } else { Color32::TRANSPARENT })
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(3));
                if ui.add(b).clicked() && !selected {
                    *value = *v;
                    changed = true;
                }
            }
        });
    });
    changed
}

pub fn rgba(c: rythmo_core::Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.0, c.1, c.2, c.3)
}
