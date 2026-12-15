//! Transport : timecode, boutons de lecture, plage, zoom, volume.

#[allow(unused_imports)]
use super::*;

impl RythmoApp {
    pub(crate) fn transport(&mut self, ui: &mut Ui) {
        let fps = self.fps();
        ui.horizontal(|ui| {
            // Timecode courant, façon afficheur de montage.
            egui::Frame::new().fill(BG0).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(10, 3)).show(ui, |ui| {
                ui.label(RichText::new(fmt_tc(self.player.time(), fps)).font(theme::timecode(16.0)).color(ACCENT));
            });
            ui.label(RichText::new(fmt_tc(self.player.duration(), fps)).font(egui::FontId::monospace(12.0)).color(TEXT2));
            ui.add_space(10.0);
            let btn = |ui: &mut Ui, text: &str, tip: &str| ui.add(egui::Button::new(RichText::new(text).size(14.0)).min_size(Vec2::new(32.0, 26.0))).on_hover_text(tip).clicked();
            if btn(ui, "⏮", "Début") {
                self.player.seek(0.0);
            }
            if btn(ui, "◀", "Image précédente (←)") {
                self.player.seek(self.player.time() - 1.0 / fps.max(1.0));
            }
            let playing = self.player.is_playing();
            if btn(ui, if playing { "⏸" } else { "▶" }, "Lecture / pause (Espace)") {
                self.player.stop_at = None;
                self.player.toggle();
            }
            if btn(ui, "▶|", "Image suivante (→)") {
                self.player.seek(self.player.time() + 1.0 / fps.max(1.0));
            }
            ui.add_space(10.0);
            match self.timeline.range {
                Some((a, b)) => {
                    ui.label(RichText::new("Plage").color(TEXT2));
                    ui.label(RichText::new(format!("{} – {}", fmt_tc(a, fps), fmt_tc(b, fps))).font(egui::FontId::monospace(12.0)).color(ACCENT));
                    if ui.button("Lire la plage").clicked() {
                        self.player.play_range(a, b);
                    }
                    if ui.small_button("✕").on_hover_text("Effacer la plage").clicked() {
                        self.timeline.range = None;
                    }
                }
                None => {}
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().slider_width = 90.0;
                let mut v = self.player.volume;
                if ui.add(egui::Slider::new(&mut v, 0.0..=1.5).show_value(false)).on_hover_text("Volume").changed() {
                    self.player.set_volume(v);
                }
                ui.label(RichText::new("Volume").color(TEXT2));
                ui.add_space(12.0);
                ui.add(egui::Slider::new(&mut self.timeline.zoom, 8.0..=2000.0).logarithmic(true).show_value(false)).on_hover_text("Ctrl + molette");
                ui.label(RichText::new("Zoom").color(TEXT2));
                ui.add_space(12.0);
                ui.checkbox(&mut self.timeline.follow, "Suivre la lecture");
            });
        });
    }
}
