//! Application : trois espaces de travail — Édition, Style, Export.

use crate::jobs::{spawn_waveform, Job};
use crate::player::Player;
use crate::preview;
use crate::theme::{self, ACCENT, BG0, BG1, BG2, LINE, OK, PLAYHEAD, TEXT, TEXT2};
use crate::timeline::{fmt_tc, Selection, Timeline};
use egui::{Color32, ColorImage, CornerRadius, Key, Margin, RichText, Stroke, TextureHandle, TextureOptions, Ui, Vec2};
use rythmo_core::{BandFont, Layout, Line, Project, Rgba, Word, PRESETS};
use rythmo_engine::models::WhisperModel;
use rythmo_engine::{AnalyzeOptions, Encoder, ExportOptions};
use rythmo_render::Renderer;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const UNDO_MAX: usize = 200;
const VIDEO_EXT: &[&str] = &["mkv", "mp4", "mov", "avi", "webm", "m4v", "ts", "mpg", "mpeg", "wmv"];

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Edit,
    Style,
    Export,
}

#[derive(PartialEq, Clone, Copy)]
enum Scope {
    Whole,
    Range,
}

#[derive(PartialEq, Clone, Copy)]
enum PreviewSource {
    Project,
    Example,
}

struct AnalyzeSettings {
    open: bool,
    model: WhisperModel,
    language: &'static str,
    gpu: bool,
    align: bool,
    cuts: bool,
    speakers: bool,
    num_speakers: Option<usize>,
    isolate: bool,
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
    Speakers,
    Export { outputs: Vec<PathBuf> },
}

struct Toast {
    text: String,
    error: bool,
    born: Instant,
}

pub struct RythmoApp {
    project: Project,
    project_path: Option<PathBuf>,
    dirty: bool,
    mode: Mode,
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
    toasts: Vec<Toast>,
    focus_word_text: bool,
    preview_source: PreviewSource,
    /// Horloge de l'aperçu animé (mode Style à l'arrêt).
    clock: Instant,
    /// Début de la boucle d'aperçu sur les dialogues du projet.
    preview_anchor: f64,
    /// Projet avant un réglage de style en cours (une seule étape d'annulation par réglage).
    style_before: Option<Project>,
}

impl RythmoApp {
    pub fn new(cc: &eframe::CreationContext<'_>, arg: Option<PathBuf>, mode: Option<&str>) -> Self {
        theme::install(&cc.egui_ctx);
        let mut app = RythmoApp {
            project: Project::default(),
            project_path: None,
            dirty: false,
            mode: Mode::Edit,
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
            analyze: AnalyzeSettings { open: false, model: WhisperModel::LargeV3Turbo, language: "fr", gpu: true, align: true, cuts: true, speakers: true, num_speakers: None, isolate: false, scope: Scope::Whole },
            export: ExportSettings { burned: true, band: true, scope: Scope::Whole, encoder: Encoder::Auto },
            toasts: Vec::new(),
            focus_word_text: false,
            preview_source: PreviewSource::Project,
            clock: Instant::now(),
            preview_anchor: 0.0,
            style_before: None,
        };
        if !app.player.has_audio_output() {
            app.error("Aucune sortie audio disponible : la lecture sera muette.");
        }
        if let Some(p) = arg {
            app.open_path(&p);
        }
        match mode {
            Some("style") => app.set_mode(Mode::Style),
            Some("export") => app.set_mode(Mode::Export),
            Some("analyze") => app.analyze.open = true,
            _ => {}
        }
        app
    }

    // ---------- Fichiers ----------

    fn open_path(&mut self, p: &Path) {
        if p.to_string_lossy().ends_with(".json") {
            self.load_project(p);
        } else {
            self.open_media(p);
        }
    }

    fn open_media(&mut self, path: &Path) {
        match self.player.open(path) {
            Ok(()) => {
                self.project.media = path.to_string_lossy().into();
                self.waveform = Some(spawn_waveform(path.to_path_buf(), self.player.audio_track));
                self.timeline.view_start = 0.0;
                self.timeline.range = None;
                self.timeline.fps = self.player.info.as_ref().map_or(25.0, |i| i.fps());
                self.video_tex = None;
            }
            Err(e) => self.error(&format!("Impossible d'ouvrir la vidéo : {e:#}")),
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
                    self.error(&format!("Média introuvable : {}. Utilisez Fichier › Ouvrir une vidéo pour le relier.", media.display()));
                }
            }
            Err(e) => self.error(&format!("Projet illisible : {e:#}")),
        }
    }

    fn save_project(&mut self, ask: bool) {
        let path = match (&self.project_path, ask) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new().add_filter("Projet RythmoCreate", &["json"]).set_file_name(self.default_name("rythmo.json")).save_file(),
        };
        if let Some(p) = path {
            match self.project.save(&p) {
                Ok(()) => {
                    self.project_path = Some(p.clone());
                    self.dirty = false;
                    self.info(&format!("Projet enregistré : {}", p.file_name().unwrap_or_default().to_string_lossy()));
                }
                Err(e) => self.error(&format!("Échec de l'enregistrement : {e:#}")),
            }
        }
    }

    fn default_name(&self, ext: &str) -> String {
        let stem = Path::new(&self.project.media).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "projet".into());
        format!("{stem}.{ext}")
    }

    fn info(&mut self, m: &str) {
        self.toasts.push(Toast { text: m.into(), error: false, born: Instant::now() });
    }
    fn error(&mut self, m: &str) {
        self.toasts.push(Toast { text: m.into(), error: true, born: Instant::now() });
    }

    fn fps(&self) -> f64 {
        self.timeline.fps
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

    fn ensure_speaker(&mut self) {
        if self.project.speakers.is_empty() {
            self.project.add_speaker("Locuteur 1");
        }
    }

    fn add_word_at_playhead(&mut self) {
        self.snapshot();
        self.ensure_speaker();
        let t = self.player.time();
        let word = Word { text: "mot".into(), start: t, end: t + 0.4 };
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
                let speaker = self.sel.line.and_then(|l| self.project.lines.get(l)).map(|l| l.speaker).unwrap_or(self.project.speakers[0].id);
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

    fn assign_speaker_id(&mut self, id: u32) {
        let Some(li) = self.sel.line else { return };
        if self.project.lines[li].speaker != id {
            self.snapshot();
            self.project.lines[li].speaker = id;
        }
    }

    // ---------- Tâches ----------

    fn chosen_range(&mut self, scope: Scope) -> Result<Option<(f64, f64)>, ()> {
        match scope {
            Scope::Whole => Ok(None),
            Scope::Range => match self.timeline.range {
                Some(r) => Ok(Some(r)),
                None => {
                    self.error("Aucune plage sélectionnée. Maj + glisser sur la règle de la timeline pour en définir une.");
                    Err(())
                }
            },
        }
    }

    fn start_analysis(&mut self) {
        let Some(media) = self.player.path.clone() else { return };
        let Ok(range) = self.chosen_range(self.analyze.scope) else { return };
        let opts = AnalyzeOptions {
            media,
            audio_track: self.player.audio_track,
            language: (self.analyze.language != "auto").then(|| self.analyze.language.to_string()),
            model: self.analyze.model,
            start: range.map_or(0.0, |r| r.0),
            duration: range.map(|r| r.1 - r.0),
            use_gpu: self.analyze.gpu,
            align: self.analyze.align,
            cuts: self.analyze.cuts,
            speakers: self.analyze.speakers,
            num_speakers: self.analyze.num_speakers,
            isolate_voices: self.analyze.isolate,
        };
        self.job = Some((Job::analyze(opts), JobKind::Analyze { range }));
        self.analyze.open = false;
    }

    fn start_export(&mut self) {
        let Some(video) = self.player.path.clone() else { return };
        let Ok(range) = self.chosen_range(self.export.scope) else { return };
        let Some(dir) = rfd::FileDialog::new().set_title("Dossier de destination").pick_folder() else { return };
        let stem = Path::new(&self.project.media).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "rythmo".into());
        let suffix = if range.is_some() { "_plage" } else { "" };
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
        if !job.status.lock().unwrap().done {
            return;
        }
        let (job, kind) = self.job.take().unwrap();
        let (error, result) = {
            let mut st = job.status.lock().unwrap();
            (st.error.take(), st.result.take())
        };
        let secs = job.started.elapsed().as_secs_f32();
        if let Some(e) = error {
            if e.contains("annulé") {
                self.info(&format!("{} annulé.", job.title));
            } else {
                self.error(&format!("{} : {e}", job.title));
            }
            return;
        }
        match kind {
            JobKind::Analyze { range } => {
                if let Some(new) = result {
                    self.snapshot();
                    self.merge_analysis(new, range);
                    let words: usize = self.project.lines.iter().map(|l| l.words.len()).sum();
                    self.info(&format!("Analyse terminée ({}) : {} répliques, {words} mots.", human_secs(secs), self.project.lines.len()));
                }
            }
            JobKind::Speakers => {
                if let Some(new) = result {
                    self.snapshot();
                    // Seuls les locuteurs changent : le texte et le timing restent ceux du projet.
                    if new.lines.len() == self.project.lines.len() {
                        for (l, n) in self.project.lines.iter_mut().zip(&new.lines) {
                            l.speaker = n.speaker;
                        }
                        self.project.speakers = new.speakers;
                        self.info(&format!("{} locuteurs identifiés.", self.project.speakers.len()));
                    } else {
                        self.error("Le projet a changé pendant l'identification : relancez-la.");
                    }
                }
            }
            JobKind::Export { outputs } => {
                let names = outputs.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).collect::<Vec<_>>().join(", ");
                self.info(&format!("Export terminé ({}) : {names}", human_secs(secs)));
            }
        }
    }

    fn merge_analysis(&mut self, new: Project, range: Option<(f64, f64)>) {
        self.ensure_speaker();
        // Locuteurs détectés : on les fait correspondre par rang à ceux du projet (noms et couleurs
        // conservés), en complétant si besoin.
        for (i, s) in new.speakers.iter().enumerate() {
            if i >= self.project.speakers.len() {
                let name = if s.name.is_empty() { format!("Locuteur {}", i + 1) } else { s.name.clone() };
                self.project.add_speaker(name);
            }
        }
        let ids: Vec<u32> = self.project.speakers.iter().map(|s| s.id).collect();
        let rank = |sp: u32| new.speakers.iter().position(|s| s.id == sp).unwrap_or(0);
        let mut lines: Vec<Line> = new
            .lines
            .into_iter()
            .map(|mut l| {
                l.speaker = ids[rank(l.speaker).min(ids.len() - 1)];
                l
            })
            .collect();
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

    // ---------- Entrées ----------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.first() {
            self.open_path(p);
        }
        if ctx.egui_wants_keyboard_input() || self.analyze.open {
            return;
        }
        let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        let (space, left, right, del, z, y, s, n, digit, shift, cmd) = ctx.input(|i| {
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::Z),
                i.key_pressed(Key::Y),
                i.key_pressed(Key::S),
                i.key_pressed(Key::N),
                (0..9).find(|&d| i.key_pressed(keys[d])),
                i.modifiers.shift,
                i.modifiers.command,
            )
        });
        if space {
            self.player.stop_at = None;
            self.player.toggle();
        }
        // ← / → : une image ; Maj : une seconde.
        let step = if shift { 1.0 } else { 1.0 / self.fps().max(1.0) };
        if left {
            self.player.seek(self.player.time() - step);
        }
        if right {
            self.player.seek(self.player.time() + step);
        }
        if del && self.mode == Mode::Edit {
            self.delete_selection();
        }
        if (cmd && z && shift) || (cmd && y) {
            self.redo();
        } else if cmd && z {
            self.undo();
        }
        if cmd && s {
            self.save_project(false);
        }
        if n && !cmd && self.mode == Mode::Edit && self.player.path.is_some() {
            self.add_word_at_playhead();
        }
        if let (Some(d), false) = (digit, cmd) {
            if let Some(id) = self.project.speakers.get(d).map(|s| s.id) {
                self.assign_speaker_id(id);
            }
        }
    }

    // ---------- Barre du haut ----------

    fn top_bar(&mut self, ui: &mut Ui) {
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
                    if theme::segmented(ui, &mut mode, &[(Mode::Edit, "Édition"), (Mode::Style, "Style"), (Mode::Export, "Export")]) {
                        self.set_mode(mode);
                    }
                }
            });
        });
    }

    fn menus(&mut self, ui: &mut Ui) {
            ui.menu_button("Fichier", |ui| {
                ui.set_min_width(220.0);
                if ui.button("Ouvrir une vidéo…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Vidéo", VIDEO_EXT).pick_file() {
                        self.open_media(&p);
                    }
                    ui.close();
                }
                if ui.button("Ouvrir un projet…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Projet RythmoCreate", &["json"]).pick_file() {
                        self.load_project(&p);
                    }
                    ui.close();
                }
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
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Annuler").shortcut_text("Ctrl+Z")).clicked() {
                    self.undo();
                    ui.close();
                }
                if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Rétablir").shortcut_text("Ctrl+Y")).clicked() {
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
            ui.menu_button("Aide", |ui| {
                ui.label(RichText::new("Raccourcis clavier").font(theme::semibold(13.0)));
                egui::Grid::new("keys").num_columns(2).spacing([18.0, 4.0]).show(ui, |ui| {
                    for (k, d) in [
                        ("Espace", "Lecture / pause"),
                        ("← →", "Image précédente / suivante"),
                        ("Maj + ← →", "Reculer / avancer d'une seconde"),
                        ("Maj + glisser la règle", "Définir une plage"),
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

    fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.preview_anchor = self.player.time();
        self.clock = Instant::now();
    }

    fn job_status(&mut self, ui: &mut Ui) {
        match &self.job {
            Some((job, _)) => {
                let (label, fraction) = {
                    let s = job.status.lock().unwrap();
                    (s.label.clone(), s.fraction)
                };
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

    // ---------- Fenêtre d'analyse ----------

    fn analyze_modal(&mut self, ctx: &egui::Context) {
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
                            self.waveform = Some(spawn_waveform(p, self.player.audio_track));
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
                if theme::primary(ui, "Lancer l'analyse", self.job.is_none()).clicked() {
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

    // ---------- Zone centrale ----------

    fn stage(&mut self, ui: &mut Ui) {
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
    fn band_to_show(&self) -> (Project, f64, bool) {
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

    fn paint_band(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect, project: &Project, t: f64) {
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

    fn start_screen(&mut self, ui: &mut Ui) {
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
            ui.add_space(26.0);
            theme::hint(ui, "Traitement 100 % local · gratuit · sans compte");
        });
    }

    // ---------- Inspecteur ----------

    fn inspector(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(8.0);
            match self.mode {
                Mode::Edit => self.edit_panel(ui),
                Mode::Style => self.style_panel(ui),
                Mode::Export => self.export_panel(ui),
            }
        });
    }

    fn edit_panel(&mut self, ui: &mut Ui) {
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

    fn selection_sections(&mut self, ui: &mut Ui) {
        let Some(li) = self.sel.line.filter(|&l| l < self.project.lines.len()) else {
            if !self.project.lines.is_empty() {
                theme::section(ui, "Sélection", |ui| theme::hint(ui, "Sélectionnez un mot dans la timeline. Double-clic pour modifier son texte."));
            }
            return;
        };
        let fps = self.fps();
        theme::section(ui, "Réplique", |ui| {
            let line = &self.project.lines[li];
            ui.label(RichText::new(line.text()).color(TEXT));
            ui.label(RichText::new(format!("{} – {}", fmt_tc(line.start(), fps), fmt_tc(line.end(), fps))).font(egui::FontId::monospace(11.5)).color(TEXT2));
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
                if ui.add_enabled(li > 0, egui::Button::new("Fusionner avec la précédente")).clicked() {
                    self.merge_with_previous();
                }
            });
        });

        let Some(wi) = self.sel.word.filter(|&w| w < self.project.lines[li].words.len()) else { return };
        theme::section(ui, "Mot", |ui| {
            let mut w = self.project.lines[li].words[wi].clone();
            let mut snap = false;
            theme::row(ui, "Texte", |ui| {
                let te = ui.add(egui::TextEdit::singleline(&mut w.text).desired_width(f32::INFINITY));
                if self.focus_word_text {
                    te.request_focus();
                    self.focus_word_text = false;
                }
                if te.gained_focus() {
                    snap = true;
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

    fn speakers_section(&mut self, ui: &mut Ui) {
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
            ui.horizontal(|ui| {
                if ui.button("Ajouter un locuteur").clicked() {
                    self.snapshot();
                    let n = self.project.speakers.len() + 1;
                    self.project.add_speaker(format!("Locuteur {n}"));
                }
                let can = self.job.is_none() && self.project.lines.len() > 1;
                if ui.add_enabled(can, egui::Button::new("Identifier automatiquement")).on_hover_text("Regroupe les répliques par voix (analyse locale)").clicked() {
                    if let Some(media) = self.player.path.clone() {
                        self.job = Some((Job::speakers(self.project.clone(), media, self.player.audio_track, self.analyze.num_speakers), JobKind::Speakers));
                    }
                }
            });
            theme::row(ui, "Nombre", |ui| speaker_count_combo(ui, "num_ed", &mut self.analyze.num_speakers));
            theme::hint(ui, "Touches 1 – 9 : attribuer la réplique sélectionnée.");
        });
    }

    fn style_panel(&mut self, ui: &mut Ui) {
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

        let st = &mut self.project.style;
        theme::section(ui, "Défilement", |ui| {
            theme::row(ui, "Vitesse", |ui| {
                interacting |= ui.add(egui::Slider::new(&mut st.pixels_per_second, 100.0..=1200.0).suffix(" px/s")).dragged();
            });
            theme::row(ui, "Barre de synchro", |ui| {
                interacting |= ui.add(egui::Slider::new(&mut st.sync_position, 0.05..=0.9).custom_formatter(|v, _| format!("{:.0} %", v * 100.0))).dragged();
            });
            theme::hint(ui, "Vitesse de référence pour une image de 1920 px de large.");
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
                self.undo.push(b);
                self.redo.clear();
            }
        }
    }

    fn export_panel(&mut self, ui: &mut Ui) {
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

    // ---------- Transport ----------

    fn transport(&mut self, ui: &mut Ui) {
        let fps = self.fps();
        ui.horizontal(|ui| {
            // Timecode courant, façon afficheur de montage.
            egui::Frame::new().fill(BG0).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(10, 3)).show(ui, |ui| {
                ui.label(RichText::new(fmt_tc(self.player.time(), fps)).font(theme::timecode(16.0)).color(ACCENT));
            });
            ui.label(RichText::new(fmt_tc(self.player.duration(), fps)).font(egui::FontId::monospace(12.0)).color(TEXT2));
            ui.add_space(10.0);
            let btn = |ui: &mut Ui, text: &str, tip: &str| ui.add(egui::Button::new(RichText::new(text).size(14.0)).min_size(Vec2::new(32.0, 26.0))).on_hover_text(tip).clicked();
            if btn(ui, "⏮", "Début") {
                self.player.seek(0.0);
            }
            if btn(ui, "◀", "Image précédente (←)") {
                self.player.seek(self.player.time() - 1.0 / fps.max(1.0));
            }
            let playing = self.player.is_playing();
            if btn(ui, if playing { "⏸" } else { "▶" }, "Lecture / pause (Espace)") {
                self.player.stop_at = None;
                self.player.toggle();
            }
            if btn(ui, "▶|", "Image suivante (→)") {
                self.player.seek(self.player.time() + 1.0 / fps.max(1.0));
            }
            ui.add_space(10.0);
            match self.timeline.range {
                Some((a, b)) => {
                    ui.label(RichText::new("Plage").color(TEXT2));
                    ui.label(RichText::new(format!("{} – {}", fmt_tc(a, fps), fmt_tc(b, fps))).font(egui::FontId::monospace(12.0)).color(ACCENT));
                    if ui.button("Lire la plage").clicked() {
                        self.player.play_range(a, b);
                    }
                    if ui.small_button("✕").on_hover_text("Effacer la plage").clicked() {
                        self.timeline.range = None;
                    }
                }
                None => {}
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().slider_width = 90.0;
                let mut v = self.player.volume;
                if ui.add(egui::Slider::new(&mut v, 0.0..=1.5).show_value(false)).on_hover_text("Volume").changed() {
                    self.player.set_volume(v);
                }
                ui.label(RichText::new("Volume").color(TEXT2));
                ui.add_space(12.0);
                ui.add(egui::Slider::new(&mut self.timeline.zoom, 8.0..=2000.0).logarithmic(true).show_value(false)).on_hover_text("Ctrl + molette");
                ui.label(RichText::new("Zoom").color(TEXT2));
                ui.add_space(12.0);
                ui.checkbox(&mut self.timeline.follow, "Suivre la lecture");
            });
        });
    }

    fn toasts(&mut self, ctx: &egui::Context) {
        self.toasts.retain(|t| t.born.elapsed() < Duration::from_secs(if t.error { 12 } else { 5 }));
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

/// Choix du nombre de locuteurs : automatique ou imposé.
fn speaker_count_combo(ui: &mut Ui, id: &str, value: &mut Option<usize>) {
    let label = |v: Option<usize>| v.map_or("Automatique".to_string(), |n| format!("{n} locuteurs"));
    egui::ComboBox::from_id_salt(id).width(140.0).selected_text(label(*value)).show_ui(ui, |ui| {
        ui.selectable_value(value, None, "Automatique");
        for n in 1..=12 {
            ui.selectable_value(value, Some(n), label(Some(n)));
        }
    });
}

fn human_secs(s: f32) -> String {
    let s = s.max(0.0) as u64;
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} min {:02} s", s / 60, s % 60),
        _ => format!("{} h {:02} min", s / 3600, (s % 3600) / 60),
    }
}

impl eframe::App for RythmoApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.player.update();
        self.poll_job();
        self.shortcuts(&ctx);
        let animating = self.mode == Mode::Style && !self.player.is_playing() && self.player.path.is_some();
        if self.player.is_playing() || self.job.is_some() || animating {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        egui::Panel::top("top").frame(egui::Frame::new().fill(BG1).inner_margin(Margin::symmetric(12, 6)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| self.top_bar(ui));
        if self.player.path.is_some() {
            egui::Panel::right("inspector")
                .default_size(340.0)
                .size_range(290.0..=520.0)
                .frame(egui::Frame::new().fill(BG1).inner_margin(Margin::symmetric(14, 6)).stroke(Stroke::new(1.0, LINE)))
                .show(ui, |ui| self.inspector(ui));
            egui::Panel::bottom("timeline").resizable(false).frame(egui::Frame::new().fill(BG1).inner_margin(Margin::symmetric(12, 8)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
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
                    self.mode = Mode::Edit;
                    self.focus_word_text = true;
                }
                if let Some(t) = out.seek {
                    self.player.stop_at = None;
                    self.player.seek(t);
                    self.preview_anchor = t;
                    self.clock = Instant::now();
                }
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0).inner_margin(Margin::same(14))).show(ui, |ui| self.stage(ui));
        self.analyze_modal(&ctx);
        self.toasts(&ctx);
    }
}
