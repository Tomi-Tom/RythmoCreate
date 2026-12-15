//! Espace Style : aperçu, préréglages, réglages de la bande.

#[allow(unused_imports)]
use super::super::*;

impl RythmoApp {
    pub(crate) fn style_panel(&mut self, ui: &mut Ui) {
        let before = self.project.clone();
        let mut interacting = false;

        theme::section(ui, "Aperçu", |ui| {
            theme::segmented(ui, &mut self.preview_source, &[(PreviewSource::Project, "Dialogues du projet"), (PreviewSource::Example, "Texte d'exemple")]);
            theme::hint(ui, "À l'arrêt, l'aperçu boucle sur 8 s à partir de la tête de lecture.");
        });

        theme::section(ui, "Préréglages", |ui| {
            let mut chosen = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for (i, p) in PRESETS.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(98.0, 46.0), egui::Sense::click());
                    let painter = ui.painter_at(rect);
                    let selected = self.project.style.background == p.background && self.project.style.text_color == p.text_color;
                    painter.rect_filled(rect, 4.0, theme::rgba(p.background).to_opaque());
                    let stroke = if selected { Stroke::new(2.0, ACCENT) } else if resp.hovered() { Stroke::new(1.0, TEXT2) } else { Stroke::new(1.0, LINE) };
                    painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);
                    painter.text(rect.left_top() + Vec2::new(8.0, 6.0), egui::Align2::LEFT_TOP, p.name, theme::semibold(12.5), theme::rgba(p.text_color).to_opaque());
                    for (k, c) in p.palette.iter().enumerate() {
                        painter.rect_filled(egui::Rect::from_min_size(rect.left_bottom() + Vec2::new(8.0 + k as f32 * 14.0, -14.0), Vec2::new(10.0, 6.0)), 1.0, theme::rgba(*c));
                    }
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        chosen = Some(i);
                    }
                }
            });
            if let Some(i) = chosen {
                PRESETS[i].apply(&mut self.project);
            }
        });

        // Part des mots qui doivent rapetisser pour tenir dans leur durée (mis en cache).
        let key = format!("{}|{}", serde_json::to_string(&self.project.style).unwrap_or_default(), self.project.lines.iter().map(|l| l.words.len()).sum::<usize>());
        if self.squash_cache.as_ref().map(|(k, _)| k != &key).unwrap_or(true) {
            let ratio = self.renderer.squash_ratio(&self.project, &self.project.style);
            self.squash_cache = Some((key, ratio));
        }
        let squash = self.squash_cache.as_ref().map_or(0.0, |(_, r)| *r);
        let mut auto_speed = false;
        let st = &mut self.project.style;
        theme::section(ui, "Défilement", |ui| {
            theme::row(ui, "Vitesse", |ui| {
                interacting |= ui.add(egui::Slider::new(&mut st.pixels_per_second, 100.0..=1200.0).suffix(" px/s")).dragged();
            });
            theme::row(ui, "Barre de synchro", |ui| {
                interacting |= ui.add(egui::Slider::new(&mut st.sync_position, 0.05..=0.9).custom_formatter(|v, _| format!("{:.0} %", v * 100.0))).dragged();
            });
            theme::hint(ui, "Vitesse de référence pour une image de 1920 px de large.");
            theme::row(ui, "Écrasement max", |ui| {
                interacting |= ui
                    .add(egui::Slider::new(&mut st.min_squash, 0.4..=1.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)))
                    .on_hover_text("En dessous, les lettres ne sont plus écrasées : le mot rapetisse en gardant ses proportions.")
                    .dragged();
            });
            if squash > 0.005 {
                ui.horizontal_wrapped(|ui| {
                    let color = if squash > 0.10 { ACCENT } else { TEXT2 };
                    ui.label(RichText::new(format!("{:.0} % des mots sont trop rapides pour leur taille et rapetissent.", squash * 100.0)).small().color(color));
                    if ui.small_button("Ajuster la vitesse").on_hover_text("Plus petite vitesse (≤ 1000 px/s) pour que 8 % des mots au plus rapetissent").clicked() {
                        auto_speed = true;
                    }
                });
            }
        });
        theme::section(ui, "Disposition", |ui| {
            theme::row(ui, "Position", |ui| {
                theme::segmented(ui, &mut st.layout, &[(Layout::Below, "Sous l'image"), (Layout::Overlay, "Incrustée")]);
            });
            theme::row(ui, "Hauteur", |ui| {
                interacting |= ui.add(egui::Slider::new(&mut st.height_ratio, 0.12..=0.5).custom_formatter(|v, _| format!("{:.0} %", v * 100.0))).dragged();
            });
            theme::row(ui, "Lignes", |ui| {
                ui.add(egui::Slider::new(&mut st.lanes, 1..=4));
            });
        });
        theme::section(ui, "Texte", |ui| {
            theme::row(ui, "Police", |ui| {
                theme::segmented(ui, &mut st.font, &[(BandFont::Straight, "Droite"), (BandFont::Rounded, "Arrondie")]);
            });
            theme::row(ui, "Taille", |ui| {
                interacting |= ui.add(egui::Slider::new(&mut st.text_scale, 0.5..=1.6).custom_formatter(|v, _| format!("{:.0} %", v * 100.0))).dragged();
            });
            theme::row(ui, "Couleurs", |ui| {
                let mut c = theme::rgba(st.text_color);
                if ui.color_edit_button_srgba(&mut c).on_hover_text("Texte à venir").changed() {
                    let [r, g, b, a] = c.to_srgba_unmultiplied();
                    st.text_color = Rgba(r, g, b, a);
                }
                ui.label(RichText::new("Texte").color(TEXT2));
                ui.add_space(8.0);
                let bgc = st.background;
                let mut c = Color32::from_rgba_unmultiplied(bgc.0, bgc.1, bgc.2, bgc.3);
                if ui.color_edit_button_srgba(&mut c).on_hover_text("Fond de la bande").changed() {
                    let [r, g, b, a] = c.to_srgba_unmultiplied();
                    st.background = Rgba(r, g, b, a);
                }
                ui.label(RichText::new("Fond").color(TEXT2));
            });
            theme::row(ui, "", |ui| {
                ui.checkbox(&mut st.outline, "Contour des lettres");
            });
            theme::hint(ui, "Le texte déjà prononcé prend la couleur du locuteur.");
        });
        theme::section(ui, "Repères", |ui| {
            ui.checkbox(&mut st.pulse, "Animation du mot en cours");
            ui.checkbox(&mut st.show_countdown, "Décompte avant chaque réplique");
            ui.checkbox(&mut st.show_names, "Nom du locuteur");
            ui.checkbox(&mut st.show_cuts, "Changements de plan");
        });
        if auto_speed && !self.project.lines.is_empty() {
            let pps = self.renderer.suggest_speed(&self.project, 0.08);
            self.project.style.pixels_per_second = pps;
            self.info(&format!("Vitesse ajustée à {pps:.0} px/s."));
        }
        if ui.button("Rétablir le style par défaut").clicked() {
            self.project.style = Default::default();
            PRESETS[0].apply(&mut self.project);
        }

        // Une seule étape d'annulation par réglage (pas une par image pendant un glissement).
        let changed = serde_json::to_string(&before.style).ok() != serde_json::to_string(&self.project.style).ok()
            || before.speakers.iter().zip(&self.project.speakers).any(|(a, b)| a.color != b.color);
        if changed {
            if self.style_before.is_none() {
                self.style_before = Some(before);
            }
            self.dirty = true;
        }
        if !interacting {
            if let Some(b) = self.style_before.take() {
                self.history.push(&b);
            }
        }
    }
}
