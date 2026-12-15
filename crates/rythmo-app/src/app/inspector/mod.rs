//! Panneau de droite, contextuel selon l'espace de travail.

mod edit;
mod export;
mod style;

#[allow(unused_imports)]
use super::*;

impl RythmoApp {
    pub(crate) fn inspector(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(8.0);
            match self.mode {
                Mode::Edit | Mode::Script => self.edit_panel(ui),
                Mode::Style => self.style_panel(ui),
                Mode::Export => self.export_panel(ui),
            }
        });
    }
}
