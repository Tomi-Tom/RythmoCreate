//! Notifications (disparaissent seules ; les erreurs restent plus longtemps).

#[allow(unused_imports)]
use super::*;

pub(crate) struct Toast {
    text: String,
    error: bool,
    born: Instant,
}

impl Toast {
    pub(crate) fn new(text: &str, error: bool) -> Toast {
        Toast { text: text.into(), error, born: Instant::now() }
    }

    fn expired(&self) -> bool {
        self.born.elapsed() > Duration::from_secs(if self.error { 12 } else { 5 })
    }
}

impl RythmoApp {
    pub(crate) fn toasts(&mut self, ctx: &egui::Context) {
        self.toasts.retain(|t| !t.expired());
        if self.toasts.is_empty() {
            return;
        }
        let mut close = None;
        egui::Area::new(egui::Id::unique("toasts")).anchor(egui::Align2::RIGHT_TOP, Vec2::new(-12.0, 44.0)).show(ctx, |ui| {
            for (i, t) in self.toasts.iter().enumerate().rev().take(4) {
                let accent = if t.error { PLAYHEAD } else { OK };
                egui::Frame::new().fill(BG2).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_max_width(440.0);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(3.0, 18.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 1.0, accent);
                        ui.label(RichText::new(&t.text).color(TEXT));
                        if ui.add(egui::Button::new(RichText::new("✕").color(TEXT2)).frame(false)).clicked() {
                            close = Some(i);
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
        if let Some(i) = close {
            self.toasts.remove(i);
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}
