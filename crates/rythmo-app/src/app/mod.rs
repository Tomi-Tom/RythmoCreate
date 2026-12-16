//! Application : trois espaces de travail — Édition, Style, Export.
//!
//! `mod.rs` porte l'état et le cycle de vie ; chaque sous-module ajoute un bloc `impl RythmoApp`
//! pour une zone de l'interface ou une responsabilité :
//!
//! | module       | rôle                                                   |
//! |--------------|--------------------------------------------------------|
//! | `topbar`     | menus, espaces de travail, état des tâches             |
//! | `stage`      | image + bande, aperçu en boucle, écran d'accueil       |
//! | `inspector`  | panneau de droite (édition, style, export)             |
//! | `transport`  | timecode, lecture, plage, zoom                         |
//! | `dialogs`    | fenêtres modales (analyse, adresse web, modèles)       |
//! | `editing`    | commandes d'édition (via `rythmo_core::edit`)          |
//! | `tasks`      | lancement et résultat des tâches de fond               |
//! | `input`      | raccourcis clavier, dépôt de fichiers                  |
//! | `toasts`     | notifications                                          |

mod dialogs;
mod editing;
mod input;
mod inspector;
mod script;
mod stage;
mod tasks;
mod toasts;
mod topbar;
mod transport;
mod widgets;

pub(crate) use widgets::{human_secs, speaker_count_combo};

pub(crate) use crate::history::History;
pub(crate) use crate::jobs::{Job, JobError, JobOutput};
pub(crate) use crate::player::Player;
pub(crate) use crate::preview;
pub(crate) use crate::settings::{autosave_path, Settings};
pub(crate) use crate::theme::{self, ACCENT, BG0, BG1, BG2, LINE, OK, PLAYHEAD, TEXT, TEXT2};
pub(crate) use crate::timeline::{fmt_tc, parse_tc, Selection, Timeline};
pub(crate) use crate::waveform;
pub(crate) use egui::{Color32, ColorImage, CornerRadius, Key, Margin, RichText, Stroke, TextureHandle, TextureOptions, Ui, Vec2};
pub(crate) use rythmo_core::{BandFont, Layout, Line, Project, Rgba, PRESETS};
pub(crate) use rythmo_engine::models::WhisperModel;
pub(crate) use rythmo_engine::{AnalyzeOptions, Encoder, ExportOptions};
pub(crate) use rythmo_render::Renderer;
pub(crate) use std::path::{Path, PathBuf};
pub(crate) use std::sync::{Arc, Mutex};
pub(crate) use std::time::{Duration, Instant};
pub(crate) use toasts::Toast;

const UNDO_MAX: usize = 200;
const AUTOSAVE_EVERY: Duration = Duration::from_secs(60);
pub(crate) const VIDEO_EXT: &[&str] = &["mkv", "mp4", "mov", "avi", "webm", "m4v", "ts", "mpg", "mpeg", "wmv"];

#[derive(PartialEq, Clone, Copy)]
pub(crate) enum Mode {
    Edit,
    Script,
    Style,
    Export,
}

#[derive(PartialEq, Clone, Copy)]
pub(crate) enum Scope {
    Whole,
    Range,
}

#[derive(PartialEq, Clone, Copy)]
pub(crate) enum PreviewSource {
    Project,
    Example,
}

pub(crate) struct AnalyzeSettings {
    pub open: bool,
    pub model: WhisperModel,
    pub language: &'static str,
    pub gpu: bool,
    pub align: bool,
    pub cuts: bool,
    pub speakers: bool,
    pub num_speakers: Option<usize>,
    pub isolate: bool,
    pub scope: Scope,
}

pub(crate) struct ExportSettings {
    pub burned: bool,
    pub band: bool,
    pub scope: Scope,
    pub encoder: Encoder,
    /// Cadence de sortie (images/s) ; 0 = celle de la source.
    pub fps: f64,
    /// Son de la vidéo exportée sans les voix d'origine (musique + bruitages).
    pub without_voices: bool,
}

/// Ce que l'application fera du résultat d'une tâche.
pub(crate) enum JobKind {
    Analyze { range: Option<(f64, f64)> },
    Speakers,
    Realign,
    Export { outputs: Vec<PathBuf> },
    Stem { output: PathBuf },
    OpenUrl,
    Models,
}

pub struct RythmoApp {
    pub(crate) project: Project,
    pub(crate) project_path: Option<PathBuf>,
    pub(crate) dirty: bool,
    pub(crate) mode: Mode,
    pub(crate) player: Player,
    pub(crate) renderer: Renderer,
    pub(crate) video_tex: Option<TextureHandle>,
    pub(crate) band_tex: Option<TextureHandle>,
    pub(crate) timeline: Timeline,
    pub(crate) sel: Selection,
    pub(crate) history: History,
    pub(crate) waveform: Option<Arc<Mutex<Vec<u8>>>>,
    pub(crate) job: Option<Job<JobKind>>,
    pub(crate) analyze: AnalyzeSettings,
    pub(crate) export: ExportSettings,
    pub(crate) settings: Settings,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) focus_word_text: bool,
    pub(crate) preview_source: PreviewSource,
    /// Horloge de l'aperçu animé (mode Style à l'arrêt).
    pub(crate) clock: Instant,
    /// Début de la boucle d'aperçu sur les dialogues du projet.
    pub(crate) preview_anchor: f64,
    /// Projet avant un réglage de style en cours (une seule étape d'annulation par réglage).
    pub(crate) style_before: Option<Project>,
    /// Fenêtre « Ouvrir une adresse web » (texte saisi).
    pub(crate) url_dialog: Option<String>,
    /// Fenêtre de gestion des modèles.
    pub(crate) models_open: bool,
    pub(crate) last_autosave: Instant,
    /// Texte de la réplique en cours de modification (index, texte d'origine, tampon).
    pub(crate) line_text: Option<(usize, String, String)>,
    /// Diagnostic « mots trop rapides » (clé du style, proportion).
    pub(crate) squash_cache: Option<(String, f32)>,
    pub(crate) script: script::ScriptState,
}

impl RythmoApp {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>, arg: Option<PathBuf>, mode: Option<&str>) -> Self {
        theme::install(&cc.egui_ctx);
        let settings = Settings::load();
        let mut player = Player::default();
        player.volume = settings.volume;
        let mut app = RythmoApp {
            project: Project::default(),
            project_path: None,
            dirty: false,
            mode: Mode::Edit,
            player,
            renderer: Renderer::new(),
            video_tex: None,
            band_tex: None,
            timeline: Timeline::default(),
            sel: Selection::default(),
            history: History::new(UNDO_MAX),
            waveform: None,
            job: None,
            analyze: AnalyzeSettings {
                open: false,
                model: WhisperModel::parse(&settings.analyze_model).unwrap_or(WhisperModel::LargeV3Turbo),
                language: match settings.analyze_language.as_str() {
                    "en" => "en",
                    "auto" => "auto",
                    _ => "fr",
                },
                gpu: settings.analyze_gpu,
                align: settings.analyze_align,
                cuts: settings.analyze_cuts,
                speakers: settings.analyze_speakers,
                num_speakers: None,
                isolate: settings.analyze_isolate,
                scope: Scope::Whole,
            },
            export: ExportSettings {
                burned: settings.export_burned,
                band: settings.export_band,
                scope: Scope::Whole,
                encoder: Encoder::Auto,
                fps: settings.export_fps,
                without_voices: settings.export_without_voices,
            },
            settings,
            toasts: Vec::new(),
            focus_word_text: false,
            preview_source: PreviewSource::Project,
            clock: Instant::now(),
            preview_anchor: 0.0,
            style_before: None,
            url_dialog: None,
            models_open: false,
            last_autosave: Instant::now(),
            line_text: None,
            squash_cache: None,
            script: script::ScriptState::default(),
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
            Some("script") => app.set_mode(Mode::Script),
            Some("analyze") => app.analyze.open = true,
            Some("models") => app.models_open = true,
            _ => {}
        }
        app
    }

    // ---------- Fichiers ----------

    pub(crate) fn open_path(&mut self, p: &Path) {
        let name = p.to_string_lossy();
        if name.ends_with(".json") {
            self.load_project(p);
        } else if rythmo_core::formats::SubtitleFormat::from_path(p).is_some() {
            self.import_subtitles(p);
        } else {
            self.open_media(p);
        }
    }

    pub(crate) fn open_media(&mut self, path: &Path) {
        match self.player.open(path) {
            Ok(()) => {
                self.project.media = path.to_string_lossy().into();
                self.waveform = Some(waveform::spawn(path.to_path_buf(), self.player.audio_track));
                self.timeline.view_start = 0.0;
                self.timeline.range = None;
                self.timeline.fps = self.player.info.as_ref().map_or(25.0, |i| i.fps());
                self.video_tex = None;
            }
            Err(e) => self.error(&format!("Impossible d'ouvrir la vidéo : {e:#}")),
        }
    }

    pub(crate) fn load_project(&mut self, path: &Path) {
        match Project::load(path) {
            Ok(p) => {
                self.set_project(p, Some(path.to_path_buf()));
                self.settings.add_recent(path);
                self.settings.save();
            }
            Err(e) => self.error(&format!("Projet illisible : {e:#}")),
        }
    }

    /// Remplace le projet courant (chargement, restauration) et relie son média.
    pub(crate) fn set_project(&mut self, p: Project, path: Option<PathBuf>) {
        let media = PathBuf::from(&p.media);
        self.project = p;
        self.project_path = path;
        self.history.clear();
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

    pub(crate) fn save_project(&mut self, ask: bool) {
        let path = match (&self.project_path, ask) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new().add_filter("Projet RythmoCreate", &["json"]).set_file_name(self.default_name("rythmo.json")).save_file(),
        };
        if let Some(p) = path {
            match self.project.save(&p) {
                Ok(()) => {
                    self.project_path = Some(p.clone());
                    self.dirty = false;
                    let _ = std::fs::remove_file(autosave_path());
                    self.settings.add_recent(&p);
                    self.settings.save();
                    self.info(&format!("Projet enregistré : {}", p.file_name().unwrap_or_default().to_string_lossy()));
                }
                Err(e) => self.error(&format!("Échec de l'enregistrement : {e:#}")),
            }
        }
    }

    /// Copie de secours périodique des modifications non enregistrées.
    fn autosave(&mut self) {
        if self.dirty && self.last_autosave.elapsed() >= AUTOSAVE_EVERY {
            self.last_autosave = Instant::now();
            let _ = std::fs::create_dir_all(crate::settings::config_dir());
            let _ = self.project.save(autosave_path());
        }
    }

    pub(crate) fn default_name(&self, ext: &str) -> String {
        let stem = Path::new(&self.project.media).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "projet".into());
        format!("{stem}.{ext}")
    }

    pub(crate) fn info(&mut self, m: &str) {
        self.toasts.push(Toast::new(m, false));
    }

    pub(crate) fn error(&mut self, m: &str) {
        self.toasts.push(Toast::new(m, true));
    }

    pub(crate) fn fps(&self) -> f64 {
        self.timeline.fps
    }

    // ---------- Historique ----------

    pub(crate) fn snapshot(&mut self) {
        self.history.push(&self.project);
        self.dirty = true;
    }

    pub(crate) fn undo(&mut self) {
        if self.history.undo(&mut self.project) {
            self.sel = self.sel.clamp(&self.project);
            self.dirty = true;
        }
    }

    pub(crate) fn redo(&mut self) {
        if self.history.redo(&mut self.project) {
            self.sel = self.sel.clamp(&self.project);
            self.dirty = true;
        }
    }

    pub(crate) fn ensure_speaker(&mut self) {
        if self.project.speakers.is_empty() {
            self.project.add_speaker("Locuteur 1");
        }
    }

    pub(crate) fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.preview_anchor = self.player.time();
        self.clock = Instant::now();
    }

    /// Mémorise les choix de l'utilisateur pour la prochaine session.
    fn store_settings(&mut self) {
        let s = &mut self.settings;
        s.analyze_model = match self.analyze.model {
            WhisperModel::Base => "base",
            WhisperModel::Small => "small",
            WhisperModel::Medium => "medium",
            WhisperModel::LargeV3Turbo => "large-v3-turbo",
        }
        .into();
        s.analyze_language = self.analyze.language.into();
        s.analyze_gpu = self.analyze.gpu;
        s.analyze_align = self.analyze.align;
        s.analyze_cuts = self.analyze.cuts;
        s.analyze_speakers = self.analyze.speakers;
        s.analyze_isolate = self.analyze.isolate;
        s.export_burned = self.export.burned;
        s.export_band = self.export.band;
        s.export_fps = self.export.fps;
        s.export_without_voices = self.export.without_voices;
        s.volume = self.player.volume;
        s.save();
    }
}

impl eframe::App for RythmoApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.player.update();
        self.poll_job();
        self.shortcuts(&ctx);
        self.autosave();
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
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0).inner_margin(Margin::same(14))).show(ui, |ui| {
            if self.mode == Mode::Script && self.player.path.is_some() {
                self.script_view(ui)
            } else {
                self.stage(ui)
            }
        });
        self.dialogs(&ctx);
        self.toasts(&ctx);
    }

    fn on_exit(&mut self) {
        self.store_settings();
        if self.dirty {
            let _ = std::fs::create_dir_all(crate::settings::config_dir());
            let _ = self.project.save(autosave_path());
        }
    }
}
