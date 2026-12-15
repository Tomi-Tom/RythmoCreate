//! Barre du haut : menus, espaces de travail, état des tâches.

#[allow(unused_imports)]
use super::*;

impl RythmoApp {
    pub(crate) fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("RythmoCreate").font(theme::semibold(14.0)).color(TEXT));
            ui.add_space(8.0);
            ui.scope(|ui| {
                // Menus sans cadre, comme dans une barre de menus classique.
                let w = &mut ui.visuals_mut().widgets.inactive;
                w.weak_bg_fill = Color32::TRANSPARENT;
                w.bg_stroke = Stroke::NONE;
                self.menus(ui);
            });
            ui.add_space(10.0);
            if let Some(name) = Path::new(&self.project.media).file_name() {
                ui.label(RichText::new(name.to_string_lossy()).color(TEXT2));
                if self.dirty {
                    ui.label(RichText::new("●").color(ACCENT).small()).on_hover_text("Modifications non enregistrées (Ctrl+S)");
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.job_status(ui);
                if self.player.path.is_some() {
                    ui.add_space(12.0);
                    let mut mode = self.mode;
                    if theme::segmented(ui, &mut mode, &[(Mode::Edit, "Édition"), (Mode::Script, "Texte"), (Mode::Style, "Style"), (Mode::Export, "Export")]) {
                        self.set_mode(mode);
                    }
                }
            });
        });
    }

    pub(crate) fn menus(&mut self, ui: &mut Ui) {
            ui.menu_button("Fichier", |ui| {
                ui.set_min_width(220.0);
                if ui.button("Ouvrir une vidéo…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Vidéo", VIDEO_EXT).pick_file() {
                        self.open_media(&p);
                    }
                    ui.close();
                }
                if ui.button("Ouvrir une adresse web…").on_hover_text("YouTube et autres sites (nécessite yt-dlp)").clicked() {
                    self.url_dialog = Some(String::new());
                    ui.close();
                }
                if ui.button("Ouvrir un projet…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Projet RythmoCreate", &["json"]).pick_file() {
                        self.load_project(&p);
                    }
                    ui.close();
                }
                let recent = self.settings.recent.clone();
                ui.add_enabled_ui(!recent.is_empty(), |ui| {
                    ui.menu_button("Projets récents", |ui| {
                        for p in recent {
                            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            if ui.button(name).on_hover_text(p.display().to_string()).clicked() {
                                self.load_project(&p);
                                ui.close();
                            }
                        }
                    });
                });
                ui.separator();
                let has_media = self.player.path.is_some();
                if ui.add_enabled(has_media, egui::Button::new("Importer des sous-titres…")).on_hover_text("Le texte est repris puis recalé mot par mot sur l'audio").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Sous-titres", &["srt", "vtt"]).pick_file() {
                        self.import_subtitles(&p);
                    }
                    ui.close();
                }
                ui.add_enabled_ui(!self.project.lines.is_empty(), |ui| {
                    ui.menu_button("Exporter les sous-titres", |ui| {
                        for f in rythmo_core::formats::SubtitleFormat::ALL {
                            if ui.button(f.name()).clicked() {
                                self.export_subtitles(f, false);
                                ui.close();
                            }
                            if ui.button(format!("{} avec noms des locuteurs", f.name())).clicked() {
                                self.export_subtitles(f, true);
                                ui.close();
                            }
                        }
                    });
                });
                ui.separator();
                if ui.add(egui::Button::new("Enregistrer").shortcut_text("Ctrl+S")).clicked() {
                    self.save_project(false);
                    ui.close();
                }
                if ui.button("Enregistrer sous…").clicked() {
                    self.save_project(true);
                    ui.close();
                }
            });
            ui.menu_button("Édition", |ui| {
                ui.set_min_width(240.0);
                if ui.add_enabled(self.history.can_undo(), egui::Button::new("Annuler").shortcut_text("Ctrl+Z")).clicked() {
                    self.undo();
                    ui.close();
                }
                if ui.add_enabled(self.history.can_redo(), egui::Button::new("Rétablir").shortcut_text("Ctrl+Y")).clicked() {
                    self.redo();
                    ui.close();
                }
                ui.separator();
                let has_media = self.player.path.is_some();
                if ui.add_enabled(has_media, egui::Button::new("Ajouter un mot à la tête de lecture").shortcut_text("N")).clicked() {
                    self.add_word_at_playhead();
                    ui.close();
                }
                if ui.add_enabled(self.sel.line.is_some(), egui::Button::new("Supprimer la sélection").shortcut_text("Suppr")).clicked() {
                    self.delete_selection();
                    ui.close();
                }
            });
            ui.menu_button("Outils", |ui| {
                ui.set_min_width(260.0);
                let ready = self.player.path.is_some() && !self.project.lines.is_empty() && !self.busy();
                if ui.add_enabled(ready, egui::Button::new("Recaler tous les mots sur l'audio")).on_hover_text("Après des corrections de texte ou un import de sous-titres").clicked() {
                    self.project.language = self.project_language();
                    self.start_realign();
                    ui.close();
                }
                if let Some((a, b)) = self.timeline.range {
                    if ui.add_enabled(ready, egui::Button::new("Recaler les mots de la plage")).clicked() {
                        self.start_realign_range(a, b);
                        ui.close();
                    }
                }
                if ui.add_enabled(ready && self.project.lines.len() > 1, egui::Button::new("Identifier les locuteurs")).clicked() {
                    self.start_speakers();
                    ui.close();
                }
                ui.separator();
                if ui.button("Modèles d'IA…").clicked() {
                    self.models_open = true;
                    ui.close();
                }
            });
            ui.menu_button("Aide", |ui| {
                ui.label(RichText::new("Raccourcis clavier").font(theme::semibold(13.0)));
                egui::Grid::new("keys").num_columns(2).spacing([18.0, 4.0]).show(ui, |ui| {
                    for (k, d) in [
                        ("Espace", "Lecture / pause"),
                        ("← →", "Image précédente / suivante"),
                        ("Maj + ← →", "Reculer / avancer d'une seconde"),
                        ("I / O", "Début / fin de plage à la tête de lecture"),
                        ("Maj + glisser la règle", "Définir une plage"),
                        ("Tab / Maj+Tab", "Mot suivant / précédent"),
                        ("Alt + ← →", "Décaler le mot d'une image (Maj : 10)"),
                        ("Glisser un mot", "Déplacer ; glisser un bord : ajuster"),
                        ("Double-clic", "Modifier le texte du mot"),
                        ("1 – 9", "Attribuer la réplique au locuteur"),
                        ("N", "Ajouter un mot"),
                        ("Suppr", "Supprimer le mot"),
                        ("Ctrl + molette", "Zoom de la timeline"),
                        ("Ctrl+Z / Ctrl+Y", "Annuler / rétablir"),
                    ] {
                        ui.label(RichText::new(k).font(egui::FontId::monospace(12.0)).color(TEXT));
                        ui.label(RichText::new(d).color(TEXT2));
                        ui.end_row();
                    }
                });
            });
    }

    pub(crate) fn job_status(&mut self, ui: &mut Ui) {
        match &self.job {
            Some(job) => {
                let (label, fraction) = job.progress();
                if ui.button("Annuler").clicked() {
                    job.cancel();
                }
                match fraction {
                    Some(f) => {
                        ui.add(egui::ProgressBar::new(f).desired_width(140.0).desired_height(6.0).fill(ACCENT));
                    }
                    None => {
                        ui.add(egui::Spinner::new().color(ACCENT).size(14.0));
                    }
                }
                ui.label(RichText::new(label).color(TEXT2));
            }
            None => {
                if self.player.path.is_some() && ui.button("Analyser les dialogues…").clicked() {
                    self.analyze.open = true;
                }
            }
        }
    }
}
