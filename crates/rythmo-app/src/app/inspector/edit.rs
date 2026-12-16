//! Espace Édition : réplique, mot, locuteurs.

#[allow(unused_imports)]
use super::super::*;

impl RythmoApp {
    pub(crate) fn edit_panel(&mut self, ui: &mut Ui) {
        if self.project.lines.is_empty() && self.job.is_none() {
            theme::section(ui, "Dialogues", |ui| {
                theme::hint(ui, "Aucun dialogue. Lancez l'analyse pour transcrire la vidéo, ou ajoutez des mots manuellement (N).");
                if theme::primary(ui, "Analyser les dialogues…", true).clicked() {
                    self.analyze.open = true;
                }
            });
        }
        self.selection_sections(ui);
        self.speakers_section(ui);
    }

    pub(crate) fn selection_sections(&mut self, ui: &mut Ui) {
        let Some(li) = self.sel.line.filter(|&l| l < self.project.lines.len()) else {
            if !self.project.lines.is_empty() {
                theme::section(ui, "Sélection", |ui| theme::hint(ui, "Sélectionnez un mot dans la timeline. Double-clic pour modifier son texte."));
            }
            return;
        };
        let fps = self.fps();
        theme::section(ui, "Réplique", |ui| {
            // Texte complet modifiable (validé par Entrée) : tampon propre à la réplique sélectionnée.
            // Le tampon est réinitialisé si la réplique change par ailleurs (annulation, autre édition).
            let current_text = self.project.lines[li].text();
            if self.line_text.as_ref().map(|(i, orig, _)| (*i, orig.as_str())) != Some((li, current_text.as_str())) {
                self.line_text = Some((li, current_text.clone(), current_text.clone()));
            }
            let mut apply = false;
            if let Some((_, _, buf)) = self.line_text.as_mut() {
                let te = ui.add(egui::TextEdit::multiline(buf).desired_rows(2).desired_width(f32::INFINITY).hint_text("Texte de la réplique"));
                apply = te.lost_focus() && *buf != current_text;
            }
            if apply {
                let text = self.line_text.as_ref().map(|(_, _, b)| b.clone()).unwrap_or_default();
                self.apply_line_text(li, &text);
            }
            if li >= self.project.lines.len() {
                return;
            }
            // Entrée / sortie de la réplique : l'entrée la déplace, la sortie l'étire.
            let (s0, e0) = (self.project.lines[li].start(), self.project.lines[li].end());
            let (mut s1, mut e1) = (s0, e0);
            let mut retime = None;
            theme::row(ui, "Entrée", |ui| {
                let r = ui.add(egui::DragValue::new(&mut s1).speed(0.01).range(0.0..=f64::MAX).custom_formatter(|x, _| fmt_tc(x, fps)).custom_parser(|t| parse_tc(t, fps)));
                if s1 != s0 {
                    retime = Some((s1, s1 + (e0 - s0), r.drag_started() || !r.dragged()));
                }
            });
            theme::row(ui, "Sortie", |ui| {
                let r = ui.add(egui::DragValue::new(&mut e1).speed(0.01).range(s0 + 0.05..=f64::MAX).custom_formatter(|x, _| fmt_tc(x, fps)).custom_parser(|t| parse_tc(t, fps)));
                if e1 != e0 {
                    retime = Some((s0, e1, r.drag_started() || !r.dragged()));
                }
            });
            if let Some((a, b, snap)) = retime {
                self.apply_line_timing(li, a, b, snap);
                return;
            }
            let line = &self.project.lines[li];
            ui.label(RichText::new(format!("Durée {:.2} s", line.end() - line.start())).small().color(TEXT2));
            let current = line.speaker;
            let names: Vec<(u32, String)> = self.project.speakers.iter().map(|s| (s.id, s.name.clone())).collect();
            let mut chosen = current;
            theme::row(ui, "Locuteur", |ui| {
                let label = names.iter().position(|(id, _)| *id == current).map(|i| format!("{}  {}", i + 1, names[i].1)).unwrap_or_default();
                egui::ComboBox::from_id_salt("speaker").width(200.0).selected_text(label).show_ui(ui, |ui| {
                    for (i, (id, n)) in names.iter().enumerate() {
                        ui.selectable_value(&mut chosen, *id, format!("{}  {n}", i + 1));
                    }
                });
            });
            if chosen != current {
                self.assign_speaker_id(chosen);
            }
            ui.horizontal(|ui| {
                if ui.button("Écouter").clicked() {
                    let l = &self.project.lines[li];
                    self.player.play_range((l.start() - 0.3).max(0.0), l.end() + 0.3);
                }
                if ui.add_enabled(!self.busy(), egui::Button::new("Recaler")).on_hover_text("Recale les mots de cette réplique sur la voix").clicked() {
                    let l = &self.project.lines[li];
                    let (a, b) = (l.start(), l.end());
                    self.start_realign_range(a, b);
                }
                if ui.add_enabled(li > 0, egui::Button::new("Fusionner avec la précédente")).clicked() {
                    self.merge_with_previous();
                }
            });
        });

        let Some(wi) = self.sel.word.filter(|&w| w < self.project.lines[li].words.len()) else { return };
        theme::section(ui, "Mot", |ui| {
            let mut w = self.project.lines[li].words[wi].clone();
            let mut snap = false;
            let mut split_text: Option<String> = None;
            theme::row(ui, "Texte", |ui| {
                let te = ui.add(egui::TextEdit::singleline(&mut w.text).desired_width(f32::INFINITY));
                if self.focus_word_text {
                    te.request_focus();
                    self.focus_word_text = false;
                }
                if te.gained_focus() {
                    snap = true;
                }
                // Plusieurs mots saisis : découpage en vrais mots (puis recalage) en quittant le champ.
                if te.lost_focus() && w.text.split_whitespace().count() != 1 {
                    split_text = Some(w.text.clone());
                }
            });
            let frame = 1.0 / fps.max(1.0);
            let mut timing = |ui: &mut Ui, label: &str, v: &mut f64, min: f64, max: f64| {
                theme::row(ui, label, |ui| {
                    if ui.small_button("◀").on_hover_text("Une image plus tôt").clicked() {
                        snap = true;
                        *v = (*v - frame).clamp(min, max);
                    }
                    let r = ui.add(egui::DragValue::new(v).speed(0.002).range(min..=max).custom_formatter(|x, _| fmt_tc(x, fps)).custom_parser(|s| s.trim().trim_end_matches('s').trim().replace(',', ".").parse::<f64>().ok()));
                    if r.drag_started() || r.gained_focus() {
                        snap = true;
                    }
                    if ui.small_button("▶").on_hover_text("Une image plus tard").clicked() {
                        snap = true;
                        *v = (*v + frame).clamp(min, max);
                    }
                });
            };
            let end = w.end;
            timing(ui, "Entrée", &mut w.start, 0.0, end - 0.02);
            let start = w.start;
            timing(ui, "Sortie", &mut w.end, start + 0.02, f64::MAX);
            theme::row(ui, "Durée", |ui| ui.label(RichText::new(format!("{:.3} s · {} images", w.duration(), (w.duration() * fps).round())).color(TEXT2)));
            if snap {
                self.snapshot();
            }
            if let Some(text) = split_text {
                self.apply_word_text(&text);
                return;
            }
            if w != self.project.lines[li].words[wi] {
                self.project.lines[li].words[wi] = w;
                self.dirty = true;
            }
            ui.horizontal(|ui| {
                if ui.button("Écouter").clicked() {
                    let w = &self.project.lines[li].words[wi];
                    self.player.play_range((w.start - 0.15).max(0.0), w.end + 0.15);
                }
                if ui.add_enabled(wi > 0, egui::Button::new("Scinder la réplique")).on_hover_text("Ce mot commence une nouvelle réplique").clicked() {
                    self.split_line();
                }
                if ui.button("Supprimer").clicked() {
                    self.delete_selection();
                }
            });
        });
    }

    pub(crate) fn speakers_section(&mut self, ui: &mut Ui) {
        theme::section(ui, "Locuteurs", |ui| {
            let lanes = self.project.style.lanes.max(1);
            let mut remove = None;
            let mut changed = false;
            for (i, s) in self.project.speakers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}", i + 1)).font(egui::FontId::monospace(12.0)).color(TEXT2));
                    let mut c = Color32::from_rgb(s.color.0, s.color.1, s.color.2);
                    if ui.color_edit_button_srgba(&mut c).changed() {
                        s.color = Rgba(c.r(), c.g(), c.b(), 255);
                        changed = true;
                    }
                    changed |= ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(140.0)).changed();
                    if lanes > 1 {
                        let mut lane = s.lane.min(lanes - 1) + 1;
                        if ui.add(egui::DragValue::new(&mut lane).range(1..=lanes).prefix("Ligne ")).on_hover_text("Ligne de la bande").changed() {
                            s.lane = lane - 1;
                            changed = true;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("✕").on_hover_text("Supprimer (répliques réattribuées au locuteur 1)").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if changed {
                self.dirty = true;
            }
            if let Some(i) = remove {
                self.remove_speaker(i);
            }
            ui.horizontal(|ui| {
                if ui.button("Ajouter un locuteur").clicked() {
                    self.snapshot();
                    let n = self.project.speakers.len() + 1;
                    self.project.add_speaker(format!("Locuteur {n}"));
                }
                let can = self.job.is_none() && self.project.lines.len() > 1;
                if ui.add_enabled(can, egui::Button::new("Identifier automatiquement")).on_hover_text("Regroupe les répliques par voix (analyse locale)").clicked() {
                    self.start_speakers();
                }
            });
            theme::row(ui, "Nombre", |ui| speaker_count_combo(ui, "num_ed", &mut self.analyze.num_speakers));
            theme::hint(ui, "Touches 1 – 9 : attribuer la réplique sélectionnée.");
        });
    }
}
