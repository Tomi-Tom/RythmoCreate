//! Espace Export : sorties, plage, encodage, récapitulatif.

#[allow(unused_imports)]
use super::super::*;

impl RythmoApp {
    pub(crate) fn export_panel(&mut self, ui: &mut Ui) {
        let fps = self.fps();
        theme::section(ui, "Sorties", |ui| {
            ui.checkbox(&mut self.export.burned, "Vidéo avec bande incrustée");
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                theme::hint(ui, "MP4 · H.264 · audio AAC");
            });
            ui.checkbox(&mut self.export.band, "Bande seule avec transparence");
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                theme::hint(ui, "MOV · ProRes 4444 avec alpha, pour un logiciel de montage");
            });
        });
        theme::section(ui, "Plage", |ui| {
            theme::segmented(ui, &mut self.export.scope, &[(Scope::Whole, "Film entier"), (Scope::Range, "Plage sélectionnée")]);
            match (self.export.scope, self.timeline.range) {
                (Scope::Range, Some((a, b))) => {
                    ui.label(RichText::new(format!("{} – {}  ({})", fmt_tc(a, fps), fmt_tc(b, fps), human_secs((b - a) as f32))).font(egui::FontId::monospace(12.0)).color(ACCENT));
                }
                (Scope::Range, None) => theme::hint(ui, "Aucune plage : Maj + glisser sur la règle de la timeline."),
                _ => {}
            }
        });
        theme::section(ui, "Encodage vidéo", |ui| {
            theme::segmented(ui, &mut self.export.encoder, &[(Encoder::Auto, "Automatique"), (Encoder::Nvenc, "NVENC"), (Encoder::X264, "x264")]);
            theme::hint(ui, "Automatique : NVENC (GPU NVIDIA) si disponible, sinon x264.");
        });
        if let Some(info) = self.player.info.clone() {
            theme::section(ui, "Récapitulatif", |ui| {
                let (bw, bh) = Renderer::band_size(&self.project.style, info.width, info.height);
                let out_h = if self.project.style.layout == Layout::Below { info.height + bh } else { info.height };
                let dur = match (self.export.scope, self.timeline.range) {
                    (Scope::Range, Some((a, b))) => b - a,
                    _ => info.duration,
                };
                egui::Grid::new("recap").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    for (k, v) in [
                        ("Durée", human_secs(dur as f32)),
                        ("Cadence", format!("{:.3} i/s", info.fps())),
                        ("Vidéo", format!("{} × {}", info.width, out_h)),
                        ("Bande", format!("{} × {}", bw, bh)),
                        ("Images", format!("{}", (dur * info.fps()).round())),
                    ] {
                        ui.label(RichText::new(k).color(TEXT2));
                        ui.label(RichText::new(v).font(egui::FontId::monospace(12.0)).color(TEXT));
                        ui.end_row();
                    }
                });
            });
        }
        let can = self.job.is_none() && self.player.path.is_some() && (self.export.burned || self.export.band);
        if theme::primary(ui, "Exporter…", can).clicked() {
            self.start_export();
        }
    }
}
