//! Fenêtres modales.

#[allow(unused_imports)]
use super::*;

impl RythmoApp {
    pub(crate) fn analyze_modal(&mut self, ctx: &egui::Context) {
        if !self.analyze.open {
            return;
        }
        let resp = egui::Modal::new(egui::Id::unique("analyze")).backdrop_color(Color32::from_black_alpha(150)).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.label(RichText::new("Analyse des dialogues").font(theme::semibold(17.0)).color(TEXT));
            theme::hint(ui, "Transcription automatique et calage de chaque mot sur la voix. Traitement entièrement local.");
            ui.add_space(10.0);

            if let Some(info) = self.player.info.clone() {
                if info.audio.len() > 1 {
                    let label = |i: usize| {
                        let a = &info.audio[i];
                        format!("Piste {} — {} {}", i + 1, a.language.clone().unwrap_or_else(|| "langue inconnue".into()), a.title.clone().unwrap_or_default())
                    };
                    let before = self.player.audio_track;
                    theme::row(ui, "Piste audio", |ui| {
                        egui::ComboBox::from_id_salt("track").width(320.0).selected_text(label(self.player.audio_track)).show_ui(ui, |ui| {
                            for i in 0..info.audio.len() {
                                ui.selectable_value(&mut self.player.audio_track, i, label(i));
                            }
                        });
                    });
                    if before != self.player.audio_track {
                        if let Some(p) = self.player.path.clone() {
                            self.waveform = Some(waveform::spawn(p, self.player.audio_track));
                        }
                        let t = self.player.time();
                        self.player.seek(t);
                    }
                }
            }
            theme::row(ui, "Langue", |ui| {
                theme::segmented(ui, &mut self.analyze.language, &[("fr", "Français"), ("en", "Anglais"), ("auto", "Automatique")]);
            });
            theme::row(ui, "Modèle", |ui| {
                let name = |m: WhisperModel| match m {
                    WhisperModel::LargeV3Turbo => "Large v3 Turbo — qualité maximale",
                    WhisperModel::Medium => "Medium — haute qualité",
                    WhisperModel::Small => "Small — équilibré",
                    WhisperModel::Base => "Base — rapide",
                };
                egui::ComboBox::from_id_salt("model").width(320.0).selected_text(name(self.analyze.model)).show_ui(ui, |ui| {
                    for m in [WhisperModel::LargeV3Turbo, WhisperModel::Medium, WhisperModel::Small, WhisperModel::Base] {
                        ui.selectable_value(&mut self.analyze.model, m, name(m));
                    }
                });
            });
            let note = match self.analyze.model {
                WhisperModel::LargeV3Turbo => "550 Mo. Recommandé avec un GPU NVIDIA.",
                WhisperModel::Medium => "540 Mo. Lent sans GPU.",
                WhisperModel::Small => "190 Mo. Adapté aux ordinateurs portables.",
                WhisperModel::Base => "60 Mo. Pour un premier essai ; plus d'erreurs.",
            };
            ui.horizontal(|ui| {
                ui.add_space(102.0);
                theme::hint(ui, &format!("{note} Téléchargé une seule fois."));
            });
            theme::row(ui, "Plage", |ui| {
                theme::segmented(ui, &mut self.analyze.scope, &[(Scope::Whole, "Film entier"), (Scope::Range, "Plage sélectionnée")]);
            });
            if self.analyze.scope == Scope::Range {
                ui.horizontal(|ui| {
                    ui.add_space(102.0);
                    match self.timeline.range {
                        Some((a, b)) => ui.label(RichText::new(format!("{} – {}", fmt_tc(a, self.fps()), fmt_tc(b, self.fps()))).font(egui::FontId::monospace(12.0)).color(ACCENT)),
                        None => ui.label(RichText::new("Aucune plage : Maj + glisser sur la règle de la timeline.").small().color(PLAYHEAD)),
                    };
                });
            }
            theme::row(ui, "Locuteurs", |ui| {
                ui.checkbox(&mut self.analyze.speakers, "Identifier");
                ui.add_enabled_ui(self.analyze.speakers, |ui| speaker_count_combo(ui, "num_an", &mut self.analyze.num_speakers));
            });
            theme::row(ui, "Options", |ui| {
                ui.vertical(|ui| {
                    ui.checkbox(&mut self.analyze.isolate, "Isoler les voix (musique, bruitages)")
                        .on_hover_text("Retire la musique et les effets avant la transcription. Recommandé pour les films ; lent sans GPU (~0,5× temps réel).");
                    ui.checkbox(&mut self.analyze.align, "Calage précis mot par mot");
                    ui.checkbox(&mut self.analyze.cuts, "Détection des changements de plan");
                    ui.checkbox(&mut self.analyze.gpu, "Accélération GPU si disponible");
                });
            });
            if !self.project.lines.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new("Les dialogues existants sur cette plage seront remplacés. Ctrl+Z pour revenir en arrière.").small().color(ACCENT));
            }
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::primary(ui, "Lancer l'analyse", !self.busy()).clicked() {
                    self.start_analysis();
                }
                if ui.button("Annuler").clicked() {
                    self.analyze.open = false;
                }
            });
        });
        if resp.should_close() {
            self.analyze.open = false;
        }
    }

    /// Affiche la fenêtre ouverte, s'il y en a une.
    pub(crate) fn dialogs(&mut self, ctx: &egui::Context) {
        self.analyze_modal(ctx);
        self.url_modal(ctx);
        self.models_window(ctx);
    }

    fn url_modal(&mut self, ctx: &egui::Context) {
        let Some(mut url) = self.url_dialog.take() else { return };
        let available = rythmo_engine::media::sources::ytdlp_available();
        let mut keep = true;
        let resp = egui::Modal::new(egui::Id::unique("url")).backdrop_color(Color32::from_black_alpha(150)).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(RichText::new("Ouvrir une adresse web").font(theme::semibold(17.0)).color(TEXT));
            theme::hint(ui, "La vidéo est téléchargée (1080p maximum) dans votre dossier Vidéos/RythmoCreate, puis ouverte.");
            ui.add_space(8.0);
            let te = ui.add(egui::TextEdit::singleline(&mut url).hint_text("https://www.youtube.com/watch?v=…").desired_width(f32::INFINITY));
            te.request_focus();
            if !available {
                ui.label(RichText::new("yt-dlp n'est pas installé. Installez-le (github.com/yt-dlp/yt-dlp) pour ouvrir des adresses web.").small().color(PLAYHEAD));
            }
            theme::hint(ui, "Respectez les droits d'auteur et les conditions d'utilisation des sites.");
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = available && rythmo_engine::media::sources::is_url(&url) && !self.busy();
                let enter = te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if theme::primary(ui, "Télécharger et ouvrir", ok).clicked() || (ok && enter) {
                    self.start_open_url(url.trim().to_string());
                    keep = false;
                }
                if ui.button("Annuler").clicked() {
                    keep = false;
                }
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if keep {
            self.url_dialog = Some(url);
        }
    }

    fn models_window(&mut self, ctx: &egui::Context) {
        if !self.models_open {
            return;
        }
        use rythmo_engine::models::{models_dir, CATALOG};
        let mut open = true;
        let mut download = Vec::new();
        egui::Window::new(RichText::new("Modèles d'IA").font(theme::semibold(15.0)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(640.0)
            .show(ctx, |ui| {
                theme::hint(ui, "Téléchargés une seule fois depuis des sources publiques, puis utilisés hors ligne. Aucun compte requis.");
                ui.add_space(6.0);
                egui::Grid::new("models").num_columns(5).striped(true).spacing([14.0, 6.0]).show(ui, |ui| {
                    for h in ["", "Modèle", "Usage", "Taille", "Licence"] {
                        ui.label(RichText::new(h).font(theme::semibold(12.5)).color(TEXT2));
                    }
                    ui.end_row();
                    for m in CATALOG {
                        let here = m.is_downloaded();
                        ui.label(RichText::new(if here { "●" } else { "○" }).color(if here { OK } else { TEXT2 }));
                        ui.label(RichText::new(m.name).color(TEXT));
                        ui.label(RichText::new(m.purpose.label()).color(TEXT2));
                        ui.label(RichText::new(format!("{} Mo", (m.size / 1_000_000).max(1))).font(egui::FontId::monospace(12.0)).color(TEXT2));
                        ui.label(RichText::new(m.license).color(TEXT2));
                        ui.end_row();
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new(format!("Dossier : {}", models_dir().display())).small().color(TEXT2));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let needed: Vec<&'static str> = self.models_for_current_analysis();
                    let missing = needed.iter().filter(|id| CATALOG.iter().any(|m| m.id == **id && !m.is_downloaded())).count();
                    if theme::primary(ui, &format!("Préparer l'analyse actuelle ({missing} à télécharger)"), missing > 0 && !self.busy()).clicked() {
                        download = needed;
                    }
                    if ui.add_enabled(!self.busy(), egui::Button::new("Tout télécharger")).clicked() {
                        download = CATALOG.iter().map(|m| m.id).collect();
                    }
                });
            });
        if !download.is_empty() {
            self.start_download_models(download);
        }
        self.models_open = open;
    }

    /// Modèles requis par les options d'analyse actuelles.
    pub(crate) fn models_for_current_analysis(&self) -> Vec<&'static str> {
        use rythmo_engine::models::*;
        let mut ids = vec![self.analyze.model.spec().id, SILERO_VAD.id];
        if self.analyze.align {
            let lang = if self.analyze.language == "auto" { "fr" } else { self.analyze.language };
            if let Some((m, v)) = alignment_for(lang) {
                ids.extend([m.id, v.id]);
            }
        }
        if self.analyze.speakers {
            ids.push(SPEAKER_RESNET34.id);
        }
        if self.analyze.isolate {
            ids.push(UVR_VOC_FT.id);
        }
        ids
    }
}
