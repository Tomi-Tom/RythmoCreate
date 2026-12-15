//! Application principale : lecteur + bande en direct, timeline éditable, réglages, analyse, export.

use crate::jobs::{spawn_waveform, Job};
use crate::player::Player;
use crate::timeline::{fmt_time, Selection, Timeline};
use egui::{Color32, ColorImage, Key, RichText, TextureHandle, TextureOptions, Ui};
use rythmo_core::{Layout, Line, Project, Rgba, Word};
use rythmo_engine::models::WhisperModel;
use rythmo_engine::{AnalyzeOptions, Encoder, ExportOptions};
use rythmo_render::Renderer;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const UNDO_MAX: usize = 200;

#[derive(PartialEq, Clone, Copy)]
enum Scope {
    Whole,
    Range,
}

struct AnalyzeSettings {
    model: WhisperModel,
    language: String,
    gpu: bool,
    align: bool,
    cuts: bool,
    scope: Scope,
}

struct ExportSettings {
    burned: bool,
    band: bool,
    scope: Scope,
    encoder: Encoder,
}

enum JobKind {
    Analyze { range: Option<(f64, f64)> },
    Export { outputs: Vec<PathBuf> },
}

pub struct RythmoApp {
    project: Project,
    project_path: Option<PathBuf>,
    dirty: bool,
    player: Player,
    renderer: Renderer,
    video_tex: Option<TextureHandle>,
    band_tex: Option<TextureHandle>,
    timeline: Timeline,
    sel: Selection,
    undo: Vec<Project>,
    redo: Vec<Project>,
    waveform: Option<Arc<Mutex<Vec<u8>>>>,
    job: Option<(Job, JobKind)>,
    analyze: AnalyzeSettings,
    export: ExportSettings,
    message: Option<(String, bool)>,
    focus_word_text: bool,
}

impl RythmoApp {
    pub fn new(cc: &eframe::CreationContext<'_>, arg: Option<PathBuf>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let mut app = RythmoApp {
            project: Project::default(),
            project_path: None,
            dirty: false,
            player: Player::default(),
            renderer: Renderer::new(),
            video_tex: None,
            band_tex: None,
            timeline: Timeline::default(),
            sel: Selection::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            waveform: None,
            job: None,
            analyze: AnalyzeSettings { model: WhisperModel::LargeV3Turbo, language: "fr".into(), gpu: true, align: true, cuts: true, scope: Scope::Whole },
            export: ExportSettings { burned: true, band: true, scope: Scope::Whole, encoder: Encoder::Auto },
            message: None,
            focus_word_text: false,
        };
        if !app.player.has_audio_output() {
            app.message = Some(("Aucune sortie audio détectée : lecture muette.".into(), true));
        }
        if let Some(p) = arg {
            if p.to_string_lossy().ends_with(".json") {
                app.load_project(&p);
            } else {
                app.open_media(&p);
            }
        }
        app
    }

    // ---------- Fichiers ----------

    fn open_media(&mut self, path: &Path) {
        match self.player.open(path) {
            Ok(()) => {
                self.project.media = path.to_string_lossy().into();
                self.waveform = Some(spawn_waveform(path.to_path_buf(), self.player.audio_track));
                self.timeline.view_start = 0.0;
                self.timeline.range = None;
            }
            Err(e) => self.error(format!("Impossible d'ouvrir la vidéo : {e:#}")),
        }
    }

    fn load_project(&mut self, path: &Path) {
        match Project::load(path) {
            Ok(p) => {
                let media = PathBuf::from(&p.media);
                self.project = p;
                self.project_path = Some(path.to_path_buf());
                self.undo.clear();
                self.redo.clear();
                self.sel = Selection::default();
                self.dirty = false;
                if media.exists() {
                    let keep = self.project.clone();
                    self.open_media(&media);
                    self.project = keep;
                } else if !self.project.media.is_empty() {
                    self.error(format!("Vidéo du projet introuvable : {}", media.display()));
                }
            }
            Err(e) => self.error(format!("Projet illisible : {e:#}")),
        }
    }

    fn save_project(&mut self, ask: bool) {
        let path = match (&self.project_path, ask) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new()
                .add_filter("Projet RythmoCreate", &["json"])
                .set_file_name(self.default_name("rythmo.json"))
                .save_file(),
        };
        if let Some(p) = path {
            match self.project.save(&p) {
                Ok(()) => {
                    self.project_path = Some(p.clone());
                    self.dirty = false;
                    self.info(format!("Projet enregistré : {}", p.display()));
                }
                Err(e) => self.error(format!("Échec de l'enregistrement : {e:#}")),
            }
        }
    }

    fn default_name(&self, ext: &str) -> String {
        let stem = Path::new(&self.project.media).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "projet".into());
        format!("{stem}.{ext}")
    }

    fn info(&mut self, m: String) {
        self.message = Some((m, false));
    }
    fn error(&mut self, m: String) {
        self.message = Some((m, true));
    }

    // ---------- Historique ----------

    fn snapshot(&mut self) {
        self.undo.push(self.project.clone());
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    fn undo(&mut self) {
        if let Some(p) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.project, p));
            self.fix_selection();
            self.dirty = true;
        }
    }

    fn redo(&mut self) {
        if let Some(p) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.project, p));
            self.fix_selection();
            self.dirty = true;
        }
    }

    fn fix_selection(&mut self) {
        match self.sel.line {
            Some(l) if l < self.project.lines.len() => {
                if self.sel.word.is_some_and(|w| w >= self.project.lines[l].words.len()) {
                    self.sel.word = None;
                }
            }
            _ => self.sel = Selection::default(),
        }
    }

    // ---------- Édition ----------

    fn selected_speaker(&self) -> u32 {
        self.sel
            .line
            .and_then(|l| self.project.lines.get(l))
            .map(|l| l.speaker)
            .or_else(|| self.project.speakers.first().map(|s| s.id))
            .unwrap_or(0)
    }

    fn ensure_speaker(&mut self) {
        if self.project.speakers.is_empty() {
            self.project.add_speaker("Voix 1");
        }
    }

    fn add_word_at_playhead(&mut self) {
        self.snapshot();
        self.ensure_speaker();
        let t = self.player.time();
        let word = Word { text: "mot".into(), start: t, end: t + 0.4 };
        // Dans la réplique sélectionnée si elle est proche, sinon nouvelle réplique.
        let target = self.sel.line.filter(|&l| {
            let line = &self.project.lines[l];
            t >= line.start() - 2.0 && t <= line.end() + 2.0
        });
        let (li, wi) = match target {
            Some(l) => {
                let words = &mut self.project.lines[l].words;
                let pos = words.iter().position(|w| w.start > t).unwrap_or(words.len());
                words.insert(pos, word);
                (l, pos)
            }
            None => {
                let speaker = self.selected_speaker();
                let pos = self.project.lines.iter().position(|l| l.start() > t).unwrap_or(self.project.lines.len());
                self.project.lines.insert(pos, Line { speaker, words: vec![word] });
                (pos, 0)
            }
        };
        self.sel = Selection { line: Some(li), word: Some(wi) };
        self.focus_word_text = true;
    }

    fn delete_selection(&mut self) {
        let Some(li) = self.sel.line else { return };
        self.snapshot();
        match self.sel.word {
            Some(wi) => {
                self.project.lines[li].words.remove(wi);
                if self.project.lines[li].words.is_empty() {
                    self.project.lines.remove(li);
                    self.sel = Selection::default();
                } else {
                    self.sel.word = Some(wi.min(self.project.lines[li].words.len() - 1));
                }
            }
            None => {
                self.project.lines.remove(li);
                self.sel = Selection::default();
            }
        }
    }

    /// Coupe la réplique : le mot sélectionné commence une nouvelle réplique.
    fn split_line(&mut self) {
        let (Some(li), Some(wi)) = (self.sel.line, self.sel.word) else { return };
        if wi == 0 {
            return;
        }
        self.snapshot();
        let rest = self.project.lines[li].words.split_off(wi);
        let speaker = self.project.lines[li].speaker;
        self.project.lines.insert(li + 1, Line { speaker, words: rest });
        self.sel = Selection { line: Some(li + 1), word: Some(0) };
    }

    fn merge_with_previous(&mut self) {
        let Some(li) = self.sel.line else { return };
        if li == 0 {
            return;
        }
        self.snapshot();
        let line = self.project.lines.remove(li);
        let prev = &mut self.project.lines[li - 1];
        let offset = prev.words.len();
        prev.words.extend(line.words);
        self.sel = Selection { line: Some(li - 1), word: self.sel.word.map(|w| w + offset) };
    }

    fn assign_speaker(&mut self, idx: usize) {
        let (Some(li), Some(sp)) = (self.sel.line, self.project.speakers.get(idx).map(|s| s.id)) else { return };
        if self.project.lines[li].speaker != sp {
            self.snapshot();
            self.project.lines[li].speaker = sp;
        }
    }

    // ---------- Tâches ----------

    fn start_analysis(&mut self) {
        let Some(media) = self.player.path.clone() else {
            self.error("Ouvre d'abord une vidéo.".into());
            return;
        };
        let range = match self.analyze.scope {
            Scope::Range => match self.timeline.range {
                Some(r) => Some(r),
                None => {
                    self.error("Sélectionne un extrait : Maj + glisser sur la règle de la timeline.".into());
                    return;
                }
            },
            Scope::Whole => None,
        };
        let opts = AnalyzeOptions {
            media,
            audio_track: self.player.audio_track,
            language: (self.analyze.language != "auto").then(|| self.analyze.language.clone()),
            model: self.analyze.model,
            start: range.map_or(0.0, |r| r.0),
            duration: range.map(|r| r.1 - r.0),
            use_gpu: self.analyze.gpu,
            align: self.analyze.align,
            cuts: self.analyze.cuts,
        };
        self.job = Some((Job::analyze(opts), JobKind::Analyze { range }));
    }

    fn start_export(&mut self) {
        let Some(video) = self.player.path.clone() else {
            self.error("Ouvre d'abord une vidéo.".into());
            return;
        };
        if !self.export.burned && !self.export.band {
            self.error("Choisis au moins une sortie.".into());
            return;
        }
        let range = match self.export.scope {
            Scope::Range => match self.timeline.range {
                Some(r) => Some(r),
                None => {
                    self.error("Sélectionne un extrait : Maj + glisser sur la règle de la timeline.".into());
                    return;
                }
            },
            Scope::Whole => None,
        };
        let Some(dir) = rfd::FileDialog::new().set_title("Dossier de sortie").pick_folder() else { return };
        let stem = Path::new(&self.project.media).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "rythmo".into());
        let suffix = if range.is_some() { "_extrait" } else { "" };
        let burned = self.export.burned.then(|| dir.join(format!("{stem}{suffix}_rythmo.mp4")));
        let band = self.export.band.then(|| dir.join(format!("{stem}{suffix}_bande.mov")));
        let outputs = burned.iter().chain(band.iter()).cloned().collect();
        let opts = ExportOptions {
            video,
            burned,
            band_only: band,
            start: range.map_or(0.0, |r| r.0),
            duration: range.map(|r| r.1 - r.0),
            audio_track: self.player.audio_track,
            encoder: self.export.encoder,
        };
        self.job = Some((Job::export(self.project.clone(), opts), JobKind::Export { outputs }));
    }

    fn poll_job(&mut self) {
        let Some((job, _)) = &self.job else { return };
        let finished = job.status.lock().unwrap().done;
        if !finished {
            return;
        }
        let (job, kind) = self.job.take().unwrap();
        let mut st = job.status.lock().unwrap();
        let secs = job.started.elapsed().as_secs_f32();
        if let Some(e) = st.error.take() {
            drop(st);
            self.error(format!("{} : {e}", job.title));
            return;
        }
        match kind {
            JobKind::Analyze { range } => {
                if let Some(new) = st.result.take() {
                    drop(st);
                    self.snapshot();
                    self.merge_analysis(new, range);
                    let words: usize = self.project.lines.iter().map(|l| l.words.len()).sum();
                    self.info(format!("Analyse terminée en {secs:.0} s : {} répliques, {words} mots.", self.project.lines.len()));
                }
            }
            JobKind::Export { outputs } => {
                drop(st);
                let list = outputs.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
                self.info(format!("Export terminé en {secs:.0} s : {list}"));
            }
        }
    }

    /// Intègre le résultat d'une analyse (film entier ou extrait) en gardant style et personnages.
    fn merge_analysis(&mut self, new: Project, range: Option<(f64, f64)>) {
        self.ensure_speaker();
        let speaker = self.project.speakers[0].id;
        let mut lines: Vec<Line> = new.lines.into_iter().map(|mut l| {
            l.speaker = speaker;
            l
        }).collect();
        match range {
            None => {
                self.project.lines = lines;
                self.project.cuts = new.cuts;
            }
            Some((a, b)) => {
                self.project.lines.retain(|l| l.end() < a || l.start() > b);
                self.project.lines.append(&mut lines);
                self.project.cuts.retain(|&c| c < a || c > b);
                self.project.cuts.extend(new.cuts);
            }
        }
        if !new.language.is_empty() {
            self.project.language = new.language;
        }
        self.project.media = new.media;
        self.project.normalize();
        self.sel = Selection::default();
    }

    // ---------- Interface ----------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (space, left, right, del, z, y, s, n, digits, shift, cmd) = ctx.input(|i| {
            let digit = (1..=9).find(|d| i.key_pressed([Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9][d - 1]));
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::Z),
                i.key_pressed(Key::Y),
                i.key_pressed(Key::S),
                i.key_pressed(Key::N),
                digit,
                i.modifiers.shift,
                i.modifiers.command,
            )
        });
        if space {
            self.player.stop_at = None;
            self.player.toggle();
        }
        let step = if shift { 5.0 } else { 1.0 };
        if left {
            self.player.seek(self.player.time() - step);
        }
        if right {
            self.player.seek(self.player.time() + step);
        }
        if del {
            self.delete_selection();
        }
        if cmd && z && shift || cmd && y {
            self.redo();
        } else if cmd && z {
            self.undo();
        }
        if cmd && s {
            self.save_project(false);
        }
        if n && !cmd {
            self.add_word_at_playhead();
        }
        if let (Some(d), false) = (digits, cmd) {
            self.assign_speaker(d - 1);
        }
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Fichier", |ui| {
                if ui.button("Ouvrir une vidéo…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Vidéo", &["mkv", "mp4", "mov", "avi", "webm", "m4v", "ts"]).pick_file() {
                        self.open_media(&p);
                    }
                }
                if ui.button("Ouvrir un projet…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Projet RythmoCreate", &["json"]).pick_file() {
                        self.load_project(&p);
                    }
                }
                ui.separator();
                if ui.button("Enregistrer   Ctrl+S").clicked() {
                    self.save_project(false);
                }
                if ui.button("Enregistrer sous…").clicked() {
                    self.save_project(true);
                }
            });
            ui.menu_button("Édition", |ui| {
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Annuler   Ctrl+Z")).clicked() {
                    self.undo();
                }
                if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Rétablir   Ctrl+Y")).clicked() {
                    self.redo();
                }
                ui.separator();
                if ui.button("Ajouter un mot à la tête de lecture   N").clicked() {
                    self.add_word_at_playhead();
                }
                if ui.button("Supprimer la sélection   Suppr").clicked() {
                    self.delete_selection();
                }
            });
            ui.menu_button("Aide", |ui| {
                ui.label("Espace : lecture / pause");
                ui.label("← / → : ±1 s (Maj : ±5 s)");
                ui.label("Clic sur la timeline : se déplacer");
                ui.label("Glisser un mot : le déplacer ; ses bords : l'étirer");
                ui.label("Double-clic sur un mot : modifier le texte");
                ui.label("Maj + glisser sur la règle : choisir un extrait");
                ui.label("Ctrl + molette : zoom ; molette : défiler");
                ui.label("1-9 : attribuer la réplique au personnage n");
                ui.label("N : nouveau mot ; Suppr : supprimer");
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = self.project_path.as_ref().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Nouveau projet".into());
                ui.label(RichText::new(format!("{name}{}", if self.dirty { " •" } else { "" })).weak());
            });
        });
    }

    fn transport(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let playing = self.player.is_playing();
            if ui.button(if playing { "⏸ Pause" } else { "▶ Lecture" }).clicked() {
                self.player.stop_at = None;
                self.player.toggle();
            }
            let range = self.timeline.range;
            if ui.add_enabled(range.is_some(), egui::Button::new("▶ Aperçu de l'extrait")).on_disabled_hover_text("Maj + glisser sur la règle de la timeline").clicked() {
                if let Some((a, b)) = range {
                    self.player.play_range(a, b);
                }
            }
            ui.label(RichText::new(format!("{} / {}", fmt_time(self.player.time()), fmt_time(self.player.duration()))).monospace());
            if let Some((a, b)) = range {
                ui.label(RichText::new(format!("Extrait {} → {}", fmt_time(a), fmt_time(b))).color(Color32::from_rgb(255, 202, 40)));
                if ui.small_button("✕").clicked() {
                    self.timeline.range = None;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut v = self.player.volume;
                if ui.add(egui::Slider::new(&mut v, 0.0..=1.5).text("Volume")).changed() {
                    self.player.set_volume(v);
                }
                ui.checkbox(&mut self.timeline.follow, "Suivre");
                ui.add(egui::Slider::new(&mut self.timeline.zoom, 8.0..=2000.0).logarithmic(true).text("Zoom"));
            });
        });
    }

    fn video_and_band(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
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
        let avail = ui.available_size();
        let (vw, vh) = self.player.info.as_ref().map_or((16.0, 9.0), |i| (i.width as f32, i.height as f32));
        let ratio = self.project.style.height_ratio;
        let below = self.project.style.layout == Layout::Below;
        let total_h_units = if below { vh * (1.0 + ratio) } else { vh };
        let scale = (avail.x / vw).min(avail.y / total_h_units).max(0.01);
        let (w, h) = (vw * scale, vh * scale);
        let band_h = (vh * ratio * scale).round();
        let total = egui::vec2(w, if below { h + band_h } else { h });
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(total, egui::Sense::hover());
            let painter = ui.painter_at(rect);
            let video_rect = egui::Rect::from_min_size(rect.min, egui::vec2(w, h));
            painter.rect_filled(video_rect, 0.0, Color32::BLACK);
            if let Some(t) = &self.video_tex {
                painter.image(t.id(), video_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            } else {
                painter.text(video_rect.center(), egui::Align2::CENTER_CENTER, "Fichier → Ouvrir une vidéo", egui::FontId::proportional(20.0), Color32::GRAY);
            }
            // Bande rendue à la résolution réelle de l'écran.
            let band_rect = if below {
                egui::Rect::from_min_size(egui::pos2(rect.left(), video_rect.bottom()), egui::vec2(w, band_h))
            } else {
                egui::Rect::from_min_size(egui::pos2(rect.left(), video_rect.bottom() - band_h), egui::vec2(w, band_h))
            };
            let ppp = ctx.pixels_per_point();
            let (pw, ph) = ((w * ppp).round().max(2.0) as u32, (band_h * ppp).round().max(2.0) as u32);
            if let Some(mut pm) = tiny_skia::Pixmap::new(pw, ph) {
                self.renderer.render(&self.project, self.player.time(), &mut pm);
                let img = ColorImage::from_rgba_premultiplied([pw as usize, ph as usize], pm.data());
                match &mut self.band_tex {
                    Some(t) => t.set(img, TextureOptions::LINEAR),
                    None => self.band_tex = Some(ctx.load_texture("band", img, TextureOptions::LINEAR)),
                }
                if let Some(t) = &self.band_tex {
                    painter.image(t.id(), band_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
        });
    }

    fn side_panel(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            self.job_ui(ui);
            egui::CollapsingHeader::new(RichText::new("🎙 Analyse").strong()).default_open(true).show(ui, |ui| self.analyze_ui(ui));
            egui::CollapsingHeader::new(RichText::new("✏ Sélection").strong()).default_open(true).show(ui, |ui| self.selection_ui(ui));
            egui::CollapsingHeader::new(RichText::new("🎭 Personnages").strong()).default_open(true).show(ui, |ui| self.speakers_ui(ui));
            egui::CollapsingHeader::new(RichText::new("🎨 Style de la bande").strong()).default_open(false).show(ui, |ui| self.style_ui(ui));
            egui::CollapsingHeader::new(RichText::new("📤 Export").strong()).default_open(true).show(ui, |ui| self.export_ui(ui));
        });
    }

    fn job_ui(&mut self, ui: &mut Ui) {
        let Some((job, _)) = &self.job else { return };
        let (label, fraction) = {
            let s = job.status.lock().unwrap();
            (s.label.clone(), s.fraction)
        };
        egui::Frame::group(ui.style()).fill(Color32::from_rgb(40, 34, 60)).show(ui, |ui| {
            ui.label(RichText::new(&job.title).strong());
            ui.label(label);
            match fraction {
                Some(f) => ui.add(egui::ProgressBar::new(f).show_percentage()),
                None => ui.add(egui::Spinner::new()),
            };
            ui.label(RichText::new(format!("{:.0} s", job.started.elapsed().as_secs_f32())).weak());
            if ui.button("Annuler").clicked() {
                job.cancel();
            }
        });
        ui.add_space(6.0);
    }

    fn analyze_ui(&mut self, ui: &mut Ui) {
        let busy = self.job.is_some();
        if let Some(info) = self.player.info.clone() {
            if info.audio.len() > 1 {
                let label = |i: usize| {
                    let a = &info.audio[i];
                    format!("Piste {} {} {}", i + 1, a.language.clone().unwrap_or_default(), a.title.clone().unwrap_or_default())
                };
                let before = self.player.audio_track;
                egui::ComboBox::from_label("Piste audio").selected_text(label(self.player.audio_track)).show_ui(ui, |ui| {
                    for i in 0..info.audio.len() {
                        ui.selectable_value(&mut self.player.audio_track, i, label(i));
                    }
                });
                if before != self.player.audio_track {
                    if let Some(p) = self.player.path.clone() {
                        self.waveform = Some(spawn_waveform(p, self.player.audio_track));
                    }
                    let t = self.player.time();
                    self.player.seek(t);
                }
            }
        }
        egui::ComboBox::from_label("Langue").selected_text(match self.analyze.language.as_str() {
            "fr" => "Français (VF)",
            "en" => "Anglais (VO)",
            _ => "Détection auto",
        }).show_ui(ui, |ui| {
            ui.selectable_value(&mut self.analyze.language, "fr".into(), "Français (VF)");
            ui.selectable_value(&mut self.analyze.language, "en".into(), "Anglais (VO)");
            ui.selectable_value(&mut self.analyze.language, "auto".into(), "Détection auto");
        });
        let model_name = |m: WhisperModel| match m {
            WhisperModel::Base => "Rapide (base)",
            WhisperModel::Small => "Équilibré (small)",
            WhisperModel::Medium => "Précis (medium)",
            WhisperModel::LargeV3Turbo => "Meilleur (large-v3-turbo)",
        };
        egui::ComboBox::from_label("Modèle").selected_text(model_name(self.analyze.model)).show_ui(ui, |ui| {
            for m in [WhisperModel::Base, WhisperModel::Small, WhisperModel::Medium, WhisperModel::LargeV3Turbo] {
                ui.selectable_value(&mut self.analyze.model, m, model_name(m));
            }
        });
        ui.checkbox(&mut self.analyze.gpu, "Utiliser le GPU si disponible");
        ui.checkbox(&mut self.analyze.align, "Calage précis mot par mot");
        ui.checkbox(&mut self.analyze.cuts, "Détecter les changements de plan");
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.analyze.scope, Scope::Whole, "Film entier");
            ui.radio_value(&mut self.analyze.scope, Scope::Range, "Extrait");
        });
        if ui.add_enabled(!busy && self.player.path.is_some(), egui::Button::new(RichText::new("Analyser les dialogues").strong())).clicked() {
            self.start_analysis();
        }
        ui.label(RichText::new("Les modèles sont téléchargés une seule fois, puis tout fonctionne hors ligne.").weak().small());
    }

    fn selection_ui(&mut self, ui: &mut Ui) {
        let Some(li) = self.sel.line.filter(|&l| l < self.project.lines.len()) else {
            ui.label(RichText::new("Clique un mot dans la timeline.").weak());
            if ui.button("➕ Mot à la tête de lecture (N)").clicked() {
                self.add_word_at_playhead();
            }
            return;
        };
        // Personnage de la réplique
        let current = self.project.lines[li].speaker;
        let mut chosen = current;
        let name = self.project.speaker(current).map(|s| s.name.clone()).unwrap_or_else(|| "?".into());
        egui::ComboBox::from_label("Personnage").selected_text(name).show_ui(ui, |ui| {
            for s in &self.project.speakers {
                ui.selectable_value(&mut chosen, s.id, &s.name);
            }
        });
        if chosen != current {
            self.snapshot();
            self.project.lines[li].speaker = chosen;
        }
        ui.label(RichText::new(self.project.lines[li].text()).italics());

        if let Some(wi) = self.sel.word.filter(|&w| w < self.project.lines[li].words.len()) {
            ui.separator();
            let mut w = self.project.lines[li].words[wi].clone();
            let te = ui.add(egui::TextEdit::singleline(&mut w.text).hint_text("texte du mot"));
            if self.focus_word_text {
                te.request_focus();
                self.focus_word_text = false;
            }
            if te.gained_focus() {
                self.snapshot();
            }
            ui.horizontal(|ui| {
                ui.label("Début");
                let r1 = ui.add(egui::DragValue::new(&mut w.start).speed(0.005).range(0.0..=f64::MAX).fixed_decimals(3).suffix(" s"));
                ui.label("Fin");
                let r2 = ui.add(egui::DragValue::new(&mut w.end).speed(0.005).range(w.start..=f64::MAX).fixed_decimals(3).suffix(" s"));
                if r1.drag_started() || r2.drag_started() {
                    self.snapshot();
                }
            });
            if w != self.project.lines[li].words[wi] {
                self.project.lines[li].words[wi] = w;
                self.dirty = true;
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("▶ Écouter").clicked() {
                    let w = &self.project.lines[li].words[wi];
                    self.player.play_range((w.start - 0.15).max(0.0), w.end + 0.15);
                }
                if ui.button("✂ Couper la réplique ici").clicked() {
                    self.split_line();
                }
                if ui.button("🗑 Supprimer le mot").clicked() {
                    self.delete_selection();
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("▶ Écouter la réplique").clicked() {
                let l = &self.project.lines[li];
                self.player.play_range((l.start() - 0.3).max(0.0), l.end() + 0.3);
            }
            if ui.button("⤴ Fusionner avec la précédente").clicked() {
                self.merge_with_previous();
            }
            if ui.button("➕ Mot (N)").clicked() {
                self.add_word_at_playhead();
            }
        });
    }

    fn speakers_ui(&mut self, ui: &mut Ui) {
        let lanes = self.project.style.lanes.max(1);
        let mut remove = None;
        let mut changed = false;
        for (i, s) in self.project.speakers.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}", i + 1)).weak());
                let mut c = Color32::from_rgba_unmultiplied(s.color.0, s.color.1, s.color.2, 255);
                if ui.color_edit_button_srgba(&mut c).changed() {
                    s.color = Rgba(c.r(), c.g(), c.b(), 255);
                    changed = true;
                }
                changed |= ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(110.0)).changed();
                let mut lane = s.lane + 1;
                if ui.add(egui::DragValue::new(&mut lane).range(1..=lanes).prefix("piste ")).changed() {
                    s.lane = lane - 1;
                    changed = true;
                }
                if ui.small_button("🗑").on_hover_text("Supprimer (les répliques passent au premier personnage)").clicked() {
                    remove = Some(i);
                }
            });
        }
        if changed {
            self.dirty = true;
        }
        if let Some(i) = remove {
            self.snapshot();
            let id = self.project.speakers.remove(i).id;
            if let Some(first) = self.project.speakers.first().map(|s| s.id) {
                for l in &mut self.project.lines {
                    if l.speaker == id {
                        l.speaker = first;
                    }
                }
            }
        }
        if ui.button("➕ Ajouter un personnage").clicked() {
            self.snapshot();
            let n = self.project.speakers.len() + 1;
            self.project.add_speaker(format!("Perso {n}"));
        }
        ui.label(RichText::new("Astuce : sélectionne une réplique et tape 1-9 pour l'attribuer.").weak().small());
    }

    fn style_ui(&mut self, ui: &mut Ui) {
        let st = &mut self.project.style;
        let mut ch = false;
        ch |= ui.add(egui::Slider::new(&mut st.pixels_per_second, 100.0..=1200.0).text("Vitesse (px/s)")).changed();
        ch |= ui.add(egui::Slider::new(&mut st.height_ratio, 0.12..=0.5).text("Hauteur de bande")).changed();
        ch |= ui.add(egui::Slider::new(&mut st.sync_position, 0.05..=0.9).text("Barre de synchro")).changed();
        ch |= ui.add(egui::Slider::new(&mut st.lanes, 1..=4).text("Pistes")).changed();
        ch |= ui.checkbox(&mut st.show_names, "Noms des personnages").changed();
        ch |= ui.checkbox(&mut st.show_countdown, "Bips de décompte").changed();
        ch |= ui.checkbox(&mut st.show_cuts, "Changements de plan").changed();
        ch |= ui.checkbox(&mut st.pulse, "Pulsation du mot en cours").changed();
        ui.horizontal(|ui| {
            ch |= ui.radio_value(&mut st.layout, Layout::Below, "Sous l'image").changed();
            ch |= ui.radio_value(&mut st.layout, Layout::Overlay, "Sur l'image").changed();
        });
        ui.horizontal(|ui| {
            ui.label("Fond");
            let b = st.background;
            let mut c = Color32::from_rgba_unmultiplied(b.0, b.1, b.2, b.3);
            if ui.color_edit_button_srgba(&mut c).changed() {
                let [r, g, bb, a] = c.to_srgba_unmultiplied();
                st.background = Rgba(r, g, bb, a);
                ch = true;
            }
        });
        if ui.button("Réinitialiser le style").clicked() {
            *st = Default::default();
            ch = true;
        }
        if ch {
            self.dirty = true;
        }
    }

    fn export_ui(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.export.burned, "Vidéo avec bande incrustée (.mp4)");
        ui.checkbox(&mut self.export.band, "Bande seule transparente (.mov ProRes 4444)");
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.export.scope, Scope::Whole, "Film entier");
            ui.radio_value(&mut self.export.scope, Scope::Range, "Extrait");
        });
        egui::ComboBox::from_label("Encodeur").selected_text(match self.export.encoder {
            Encoder::Auto => "Auto (GPU si dispo)",
            Encoder::Nvenc => "NVIDIA NVENC",
            Encoder::X264 => "x264 (CPU)",
        }).show_ui(ui, |ui| {
            ui.selectable_value(&mut self.export.encoder, Encoder::Auto, "Auto (GPU si dispo)");
            ui.selectable_value(&mut self.export.encoder, Encoder::Nvenc, "NVIDIA NVENC");
            ui.selectable_value(&mut self.export.encoder, Encoder::X264, "x264 (CPU)");
        });
        if ui.add_enabled(self.job.is_none() && self.player.path.is_some(), egui::Button::new(RichText::new("Exporter…").strong())).clicked() {
            self.start_export();
        }
    }
}

impl eframe::App for RythmoApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.player.update();
        self.poll_job();
        self.shortcuts(&ctx);
        // Rafraîchissement continu pendant la lecture ou une tâche.
        if self.player.is_playing() || self.job.is_some() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        if let Some((msg, err)) = self.message.clone() {
            egui::Panel::bottom("status").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(msg).color(if err { Color32::from_rgb(255, 110, 110) } else { Color32::LIGHT_GREEN }));
                    if ui.small_button("✕").clicked() {
                        self.message = None;
                    }
                });
            });
        }
        egui::Panel::right("inspector").default_size(340.0).show(ui, |ui| self.side_panel(ui));
        egui::Panel::bottom("timeline").resizable(false).show(ui, |ui| {
            ui.add_space(4.0);
            self.transport(ui);
            ui.add_space(4.0);
            let peaks = self.waveform.as_ref().map(|w| w.lock().unwrap().clone()).unwrap_or_default();
            let (now, dur, playing) = (self.player.time(), self.player.duration(), self.player.is_playing());
            let out = self.timeline.ui(ui, &mut self.project, &mut self.sel, now, dur, playing, &peaks);
            if out.begin_edit {
                self.snapshot();
            }
            if out.changed {
                self.dirty = true;
            }
            if out.edit_text {
                self.focus_word_text = true;
            }
            if let Some(t) = out.seek {
                self.player.stop_at = None;
                self.player.seek(t);
            }
            ui.add_space(6.0);
        });
        egui::CentralPanel::default().show(ui, |ui| self.video_and_band(ui));
    }
}
