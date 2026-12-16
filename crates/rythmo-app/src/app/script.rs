//! Espace Texte : toutes les répliques comme un script éditable, avec rechercher / remplacer.

#[allow(unused_imports)]
use super::*;
use rythmo_core::edit;

const ROW_H: f32 = 30.0;

/// État de l'éditeur de script.
pub(crate) struct ScriptState {
    /// Réplique en cours de modification : (index, texte d'origine, tampon).
    editing: Option<(usize, String, String)>,
    pub find: String,
    pub replace: String,
    pub ignore_case: bool,
    /// Faire défiler jusqu'à la réplique en cours de lecture.
    pub follow: bool,
}

impl Default for ScriptState {
    fn default() -> Self {
        ScriptState { editing: None, find: String::new(), replace: String::new(), ignore_case: true, follow: true }
    }
}

impl RythmoApp {
    pub(crate) fn script_view(&mut self, ui: &mut Ui) {
        let fps = self.fps();
        // --- Barre : rechercher / remplacer ---
        let matches = edit::find_lines(&self.project, &self.script.find, self.script.ignore_case);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Rechercher").color(TEXT2));
            ui.add(egui::TextEdit::singleline(&mut self.script.find).desired_width(180.0).hint_text("mot ou expression"));
            ui.label(RichText::new("Remplacer par").color(TEXT2));
            ui.add(egui::TextEdit::singleline(&mut self.script.replace).desired_width(180.0));
            ui.checkbox(&mut self.script.ignore_case, "Ignorer la casse");
            let n = matches.len();
            if ui.add_enabled(n > 0, egui::Button::new(format!("Remplacer ({n})"))).clicked() {
                self.snapshot();
                let (f, r, ci) = (self.script.find.clone(), self.script.replace.clone(), self.script.ignore_case);
                let changed = edit::replace_all(&mut self.project, &f, &r, ci);
                self.script.editing = None;
                self.info(&format!("{changed} répliques modifiées. Les mots ajoutés ou retirés sont à recaler (Outils › Recaler)."));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.checkbox(&mut self.script.follow, "Suivre la lecture");
                ui.label(RichText::new(format!("{} répliques", self.project.lines.len())).color(TEXT2));
            });
        });
        ui.add_space(4.0);
        if self.project.lines.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| theme::hint(ui, "Aucune réplique. Lancez l'analyse ou importez des sous-titres (Fichier › Importer des sous-titres…)."));
            return;
        }

        let now = self.player.time();
        let current = self.project.lines.iter().position(|l| now >= l.start() && now <= l.end());
        let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let (true, Some(c), true) = (self.script.follow, current, self.player.is_playing()) {
            scroll = scroll.vertical_scroll_offset((c as f32 * (ROW_H + ui.spacing().item_spacing.y) - 120.0).max(0.0));
        }
        let speakers: Vec<(u32, String, Color32)> = self.project.speakers.iter().map(|s| (s.id, s.name.clone(), theme::rgba(s.color))).collect();
        let mut seek = None;
        let mut apply: Option<(usize, String)> = None;
        let mut set_speaker: Option<(usize, u32)> = None;
        let mut play: Option<usize> = None;
        // (réplique, entrée, sortie, mémoriser l'état pour l'annulation)
        let mut retime: Option<(usize, f64, f64, bool)> = None;

        scroll.show_rows(ui, ROW_H, self.project.lines.len(), |ui, range| {
            for li in range {
                let line = &self.project.lines[li];
                let selected = self.sel.line == Some(li);
                let is_current = current == Some(li);
                let hit = matches.binary_search(&li).is_ok();
                let fill = if is_current { ACCENT.gamma_multiply(0.14) } else if selected { BG2 } else { Color32::TRANSPARENT };
                egui::Frame::new().fill(fill).corner_radius(CornerRadius::same(3)).inner_margin(Margin::symmetric(6, 2)).show(ui, |ui| {
                    ui.set_height(ROW_H - 4.0);
                    ui.horizontal(|ui| {
                        // Numéro : clic = aller à la réplique.
                        let tc = ui.add(egui::Button::new(RichText::new(format!("{:>4}", li + 1)).font(egui::FontId::monospace(12.0)).color(if hit { ACCENT } else { TEXT2 })).frame(false));
                        if tc.on_hover_text("Aller à cette réplique").clicked() {
                            seek = Some((li, line.start()));
                        }
                        // Locuteur (pastille colorée + menu).
                        let (name, color) = speakers.iter().find(|s| s.0 == line.speaker).map(|s| (s.1.clone(), s.2)).unwrap_or(("?".into(), TEXT2));
                        egui::ComboBox::from_id_salt(("spk", li)).width(120.0).selected_text(RichText::new(name).color(color)).show_ui(ui, |ui| {
                            for (id, n, c) in &speakers {
                                if ui.selectable_label(*id == line.speaker, RichText::new(n).color(*c)).clicked() {
                                    set_speaker = Some((li, *id));
                                }
                            }
                        });
                        if ui.small_button("▶").on_hover_text("Écouter la réplique").clicked() {
                            play = Some(li);
                        }
                        // Entrée / sortie : glisser ou saisir (secondes). L'entrée déplace la réplique,
                        // la sortie l'étire ; les mots suivent.
                        let (s0, e0) = (line.start(), line.end());
                        let (mut s1, mut e1) = (s0, e0);
                        let tc = |x: f64, _: std::ops::RangeInclusive<usize>| fmt_tc(x, fps);
                        let parse = |t: &str| parse_tc(t, fps);
                        let rs = ui.add(egui::DragValue::new(&mut s1).speed(0.01).range(0.0..=f64::MAX).custom_formatter(tc).custom_parser(parse)).on_hover_text("Entrée : déplace la réplique");
                        let re = ui.add(egui::DragValue::new(&mut e1).speed(0.01).range(s0 + 0.05..=f64::MAX).custom_formatter(tc).custom_parser(parse)).on_hover_text("Sortie : étire ou resserre la réplique");
                        // Une seule étape d'annulation par glissement (au début), ou par saisie.
                        let first = |r: &egui::Response| r.drag_started() || !r.dragged();
                        if s1 != s0 {
                            retime = Some((li, s1, s1 + (e0 - s0), first(&rs)));
                        } else if e1 != e0 {
                            retime = Some((li, s0, e1, first(&re)));
                        }
                        // Texte : tampon propre à la ligne en cours de modification.
                        let mut text = match &self.script.editing {
                            Some((i, _, buf)) if *i == li => buf.clone(),
                            _ => line.text(),
                        };
                        let te = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY).font(egui::FontId::proportional(14.5)));
                        if te.changed() {
                            let orig = match &self.script.editing {
                                Some((i, o, _)) if *i == li => o.clone(),
                                _ => line.text(),
                            };
                            self.script.editing = Some((li, orig, text.clone()));
                        }
                        if te.lost_focus() {
                            if let Some((i, orig, buf)) = self.script.editing.take() {
                                if i == li && buf != orig {
                                    apply = Some((li, buf));
                                }
                            }
                        }
                        if te.gained_focus() {
                            self.sel = Selection { line: Some(li), word: None };
                        }
                    });
                });
            }
        });

        if let Some((li, text)) = apply {
            self.apply_line_text(li, &text);
        }
        if let Some((li, a, b, snapshot)) = retime {
            self.apply_line_timing(li, a, b, snapshot);
        }
        if let Some((li, id)) = set_speaker {
            self.sel = Selection { line: Some(li), word: None };
            self.assign_speaker_id(id);
        }
        if let Some((li, t)) = seek {
            self.sel = Selection { line: Some(li), word: Some(0) };
            self.player.stop_at = None;
            self.player.seek(t);
        }
        if let Some(li) = play {
            let l = &self.project.lines[li];
            self.player.play_range((l.start() - 0.3).max(0.0), l.end() + 0.3);
        }
    }
}
