//! Zone centrale : image, bande, aperçu en boucle, écran d'accueil.

#[allow(unused_imports)]
use super::*;

impl RythmoApp {
    pub(crate) fn stage(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.player.path.is_none() {
            self.start_screen(ui);
            return;
        }
        if self.player.frame_dirty {
            if let Some(f) = &self.player.frame {
                let img = ColorImage::from_rgba_unmultiplied([f.width as usize, f.height as usize], &f.rgba);
                match &mut self.video_tex {
                    Some(t) => t.set(img, TextureOptions::LINEAR),
                    None => self.video_tex = Some(ctx.load_texture("video", img, TextureOptions::LINEAR)),
                }
            }
            self.player.frame_dirty = false;
        }
        let (band_project, t, looping) = self.band_to_show();

        let avail = ui.available_size();
        let (vw, vh) = self.player.info.as_ref().map_or((16.0, 9.0), |i| (i.width as f32, i.height as f32));
        let ratio = self.project.style.height_ratio;
        let below = self.project.style.layout == Layout::Below;
        let total_units = if below { vh * (1.0 + ratio) } else { vh };
        let scale = (avail.x / vw).min((avail.y - 22.0) / total_units).max(0.01);
        let (w, h) = (vw * scale, vh * scale);
        let band_h = (vh * ratio * scale).round();
        let total = Vec2::new(w, if below { h + band_h } else { h });
        ui.vertical_centered(|ui| {
            ui.add_space(((avail.y - 22.0 - total.y) * 0.5).max(0.0));
            let (rect, _) = ui.allocate_exact_size(total, egui::Sense::hover());
            let painter = ui.painter_at(rect.expand(1.0));
            let video_rect = egui::Rect::from_min_size(rect.min, Vec2::new(w, h));
            painter.rect_filled(rect, 0.0, Color32::BLACK);
            if let Some(t) = &self.video_tex {
                painter.image(t.id(), video_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            let band_rect = if below {
                egui::Rect::from_min_size(egui::pos2(rect.left(), video_rect.bottom()), Vec2::new(w, band_h))
            } else {
                egui::Rect::from_min_size(egui::pos2(rect.left(), video_rect.bottom() - band_h), Vec2::new(w, band_h))
            };
            self.paint_band(&ctx, &painter, band_rect, &band_project, t);
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, LINE), egui::StrokeKind::Outside);

            // Légende sous l'image : timecode et état de l'aperçu.
            ui.horizontal(|ui| {
                ui.set_width(w);
                if looping {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let what = match self.preview_source {
                            PreviewSource::Example => "Aperçu en boucle — texte d'exemple",
                            PreviewSource::Project => "Aperçu en boucle — dialogues du projet",
                        };
                        ui.label(RichText::new(what).small().color(ACCENT));
                    });
                }
            });
        });
    }

    /// Projet, instant, et indicateur « aperçu en boucle » pour la bande à afficher.
    pub(crate) fn band_to_show(&self) -> (Project, f64, bool) {
        if self.mode != Mode::Style || self.player.is_playing() {
            return (self.project.clone(), self.player.time(), false);
        }
        let elapsed = self.clock.elapsed().as_secs_f64();
        let window = 8.0;
        let has_words = self.project.lines.iter().any(|l| l.end() > self.preview_anchor && l.start() < self.preview_anchor + window);
        if self.preview_source == PreviewSource::Project && has_words {
            (self.project.clone(), self.preview_anchor + elapsed % window, true)
        } else {
            let t = elapsed % preview::DIALOGUE_PERIOD + preview::DIALOGUE_PERIOD;
            (preview::dialogue_project(&self.project, t), t, true)
        }
    }

    pub(crate) fn paint_band(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect, project: &Project, t: f64) {
        let ppp = ctx.pixels_per_point();
        let (pw, ph) = ((rect.width() * ppp).round().max(2.0) as u32, (rect.height() * ppp).round().max(2.0) as u32);
        let Some(mut pm) = tiny_skia::Pixmap::new(pw, ph) else { return };
        self.renderer.render(project, t, &mut pm);
        let img = ColorImage::from_rgba_premultiplied([pw as usize, ph as usize], pm.data());
        match &mut self.band_tex {
            Some(tex) => tex.set(img, TextureOptions::LINEAR),
            None => self.band_tex = Some(ctx.load_texture("band", img, TextureOptions::LINEAR)),
        }
        if let Some(tex) = &self.band_tex {
            painter.image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    pub(crate) fn start_screen(&mut self, ui: &mut Ui) {
        let avail = ui.available_size();
        ui.vertical_centered(|ui| {
            ui.add_space((avail.y * 0.5 - 110.0).max(10.0));
            ui.label(RichText::new("RythmoCreate").font(theme::semibold(26.0)).color(TEXT));
            ui.label(RichText::new("Création de bandes rythmo pour le doublage").color(TEXT2));
            ui.add_space(22.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(460.0, 120.0), egui::Sense::click());
            let hovered = resp.hovered() || ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
            let p = ui.painter();
            p.rect_filled(rect, 6.0, if hovered { BG2 } else { BG1 });
            p.rect_stroke(rect, 6.0, Stroke::new(1.0, if hovered { ACCENT } else { LINE }), egui::StrokeKind::Inside);
            p.text(rect.center() - Vec2::new(0.0, 12.0), egui::Align2::CENTER_CENTER, "Déposez une vidéo ou un projet ici", theme::semibold(14.0), TEXT);
            p.text(rect.center() + Vec2::new(0.0, 14.0), egui::Align2::CENTER_CENTER, "MKV, MP4, MOV, AVI, WebM — ou un fichier .rythmo.json", egui::FontId::proportional(12.0), TEXT2);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Vidéo ou projet", &[VIDEO_EXT, &["json"]].concat()).pick_file() {
                    self.open_path(&p);
                }
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 290.0).max(0.0) * 0.5);
                if theme::primary(ui, "Ouvrir une vidéo…", true).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Vidéo", VIDEO_EXT).pick_file() {
                        self.open_media(&p);
                    }
                }
                if ui.add(egui::Button::new("Ouvrir un projet…").min_size(Vec2::new(0.0, 28.0))).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Projet RythmoCreate", &["json"]).pick_file() {
                        self.load_project(&p);
                    }
                }
            });
            ui.add_space(8.0);
            if ui.add(egui::Button::new(RichText::new("Ouvrir une adresse web…").color(TEXT2)).frame(false)).clicked() {
                self.url_dialog = Some(String::new());
            }
            // Session interrompue : copie de secours disponible.
            let backup = autosave_path();
            if backup.exists() {
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 360.0).max(0.0) * 0.5);
                    ui.label(RichText::new("Des modifications n'ont pas été enregistrées.").color(ACCENT));
                    if ui.button("Restaurer").clicked() {
                        match Project::load(&backup) {
                            Ok(p) => {
                                self.set_project(p, None);
                                self.dirty = true;
                            }
                            Err(e) => self.error(&format!("Copie de secours illisible : {e:#}")),
                        }
                    }
                    if ui.small_button("Ignorer").clicked() {
                        let _ = std::fs::remove_file(&backup);
                    }
                });
            }
            let recent: Vec<PathBuf> = self.settings.recent.iter().filter(|p| p.exists()).take(5).cloned().collect();
            if !recent.is_empty() {
                ui.add_space(22.0);
                ui.label(RichText::new("Projets récents").font(theme::semibold(12.5)).color(TEXT2));
                for p in recent {
                    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    if ui.add(egui::Button::new(RichText::new(name).color(TEXT)).frame(false)).on_hover_text(p.display().to_string()).clicked() {
                        self.load_project(&p);
                    }
                }
            }
            ui.add_space(26.0);
            theme::hint(ui, "Traitement 100 % local · gratuit · sans compte");
        });
    }
}
