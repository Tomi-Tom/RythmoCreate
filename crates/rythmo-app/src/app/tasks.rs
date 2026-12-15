//! Lancement des tâches de fond et intégration de leurs résultats dans le projet.

#[allow(unused_imports)]
use super::*;
use rythmo_core::formats::{srt::WriteOptions, SubtitleFormat};
use rythmo_engine::media::sources;
use rythmo_engine::models::CATALOG;

impl RythmoApp {
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn run(&mut self, title: &str, kind: JobKind, work: impl FnOnce(&mut rythmo_engine::Task) -> anyhow::Result<JobOutput> + Send + 'static) {
        if self.busy() {
            self.error("Une tâche est déjà en cours.");
            return;
        }
        self.job = Some(Job::spawn(title, kind, work));
    }

    pub(crate) fn chosen_range(&mut self, scope: Scope) -> Result<Option<(f64, f64)>, ()> {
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

    pub(crate) fn start_analysis(&mut self) {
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
        self.analyze.open = false;
        self.run("Analyse", JobKind::Analyze { range }, move |task| Ok(JobOutput::Project(rythmo_engine::analyze(&opts, task)?)));
    }

    pub(crate) fn start_speakers(&mut self) {
        let mut project = self.project.clone();
        let (track, num, gpu) = (self.player.audio_track, self.analyze.num_speakers, self.analyze.gpu);
        self.run("Identification des locuteurs", JobKind::Speakers, move |task| {
            rythmo_engine::identify_speakers(&mut project, track, num, gpu, task)?;
            Ok(JobOutput::Project(project))
        });
    }

    pub(crate) fn start_realign(&mut self) {
        let mut project = self.project.clone();
        let (track, gpu) = (self.player.audio_track, self.analyze.gpu);
        self.run("Calage mot par mot", JobKind::Realign, move |task| {
            rythmo_engine::realign(&mut project, track, gpu, task)?;
            Ok(JobOutput::Project(project))
        });
    }

    /// Recale seulement les répliques comprises dans [a, b] (rapide : n'extrait que cet audio).
    pub(crate) fn start_realign_range(&mut self, a: f64, b: f64) {
        self.project.language = self.project_language();
        let mut project = self.project.clone();
        let (track, gpu) = (self.player.audio_track, self.analyze.gpu);
        self.run("Calage mot par mot", JobKind::Realign, move |task| {
            rythmo_engine::realign_range(&mut project, a, b, track, gpu, task)?;
            Ok(JobOutput::Project(project))
        });
    }

    pub(crate) fn start_export(&mut self) {
        let Some(video) = self.player.path.clone() else { return };
        let Ok(range) = self.chosen_range(self.export.scope) else { return };
        let mut dialog = rfd::FileDialog::new().set_title("Dossier de destination");
        if let Some(d) = &self.settings.export_dir {
            dialog = dialog.set_directory(d);
        }
        let Some(dir) = dialog.pick_folder() else { return };
        self.settings.export_dir = Some(dir.clone());
        let stem = Path::new(&self.project.media).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "rythmo".into());
        let suffix = if range.is_some() { "_plage" } else { "" };
        let burned = self.export.burned.then(|| dir.join(format!("{stem}{suffix}_rythmo.mp4")));
        let band = self.export.band.then(|| dir.join(format!("{stem}{suffix}_bande.mov")));
        let outputs = burned.iter().chain(band.iter()).cloned().collect();
        let mut opts = ExportOptions {
            video: video.clone(),
            burned,
            band_only: band,
            start: range.map_or(0.0, |r| r.0),
            duration: range.map(|r| r.1 - r.0),
            audio_track: self.player.audio_track,
            audio_override: None,
            fps: (self.export.fps > 0.0).then_some(self.export.fps),
            encoder: self.export.encoder,
        };
        let project = self.project.clone();
        let (without_voices, gpu) = (self.export.without_voices && opts.burned.is_some(), self.analyze.gpu);
        let tmp = crate::settings::config_dir().join("export-sans-voix.flac");
        self.run("Export", JobKind::Export { outputs }, move |task| {
            if without_voices {
                // Piste musique + bruitages calculée pour la même plage, puis utilisée comme son.
                let source = rythmo_engine::AudioSource::new(&video, opts.audio_track).range(opts.start, opts.duration);
                std::fs::create_dir_all(tmp.parent().unwrap())?;
                rythmo_engine::write_stem(&source, rythmo_engine::Stem::WithoutVoices, &tmp, gpu, task)?;
                opts.audio_override = Some(tmp.clone());
            }
            let result = rythmo_engine::export(&project, &opts, task);
            let _ = std::fs::remove_file(&tmp);
            result?;
            Ok(JobOutput::Done)
        });
    }

    /// Enregistre seulement la piste sans voix (ou les voix seules) en FLAC.
    pub(crate) fn start_stem_export(&mut self, stem: rythmo_engine::Stem) {
        let Some(media) = self.player.path.clone() else { return };
        let Ok(range) = self.chosen_range(self.export.scope) else { return };
        let suffix = if stem == rythmo_engine::Stem::WithoutVoices { "sans-voix" } else { "voix" };
        let Some(output) = rfd::FileDialog::new().add_filter("FLAC", &["flac"]).set_file_name(self.default_name(&format!("{suffix}.flac"))).save_file() else { return };
        let source = rythmo_engine::AudioSource::new(&media, self.player.audio_track).range(range.map_or(0.0, |r| r.0), range.map(|r| r.1 - r.0));
        let (gpu, out) = (self.analyze.gpu, output.clone());
        self.run("Séparation des voix", JobKind::Stem { output }, move |task| {
            rythmo_engine::write_stem(&source, stem, &out, gpu, task)?;
            Ok(JobOutput::Done)
        });
    }

    /// Ouvre une adresse web (YouTube…) : téléchargement via yt-dlp puis ouverture.
    pub(crate) fn start_open_url(&mut self, url: String) {
        self.run("Téléchargement", JobKind::OpenUrl, move |task| Ok(JobOutput::File(sources::download(&url, &sources::downloads_dir(), task)?)));
    }

    /// Télécharge tous les modèles nécessaires à l'analyse choisie (utilisation hors ligne ensuite).
    pub(crate) fn start_download_models(&mut self, ids: Vec<&'static str>) {
        self.run("Téléchargement des modèles", JobKind::Models, move |task| {
            for m in CATALOG.iter().filter(|m| ids.contains(&m.id)) {
                m.ensure(task)?;
            }
            Ok(JobOutput::Done)
        });
    }

    /// Importe des sous-titres comme dialogues du projet, puis propose le recalage sur l'audio.
    pub(crate) fn import_subtitles(&mut self, path: &Path) {
        let Some(format) = SubtitleFormat::from_path(path) else { return };
        let result = std::fs::read_to_string(path).map_err(anyhow::Error::from).and_then(|t| format.parse(&t));
        match result {
            Ok(lines) => {
                self.snapshot();
                self.ensure_speaker();
                let speaker = self.project.speakers[0].id;
                self.project.lines = lines.into_iter().map(|mut l| {
                    l.speaker = speaker;
                    l
                }).collect();
                self.project.normalize();
                self.sel = Selection::default();
                let n = self.project.lines.len();
                if self.player.path.is_some() && rythmo_engine::stages::align::supports(&self.project_language()) {
                    self.project.language = self.project_language();
                    self.info(&format!("{n} répliques importées. Calage sur l'audio en cours…"));
                    self.start_realign();
                } else {
                    self.info(&format!("{n} répliques importées (timing des sous-titres)."));
                }
            }
            Err(e) => self.error(&format!("Sous-titres illisibles : {e:#}")),
        }
    }

    /// Langue du projet, ou celle choisie pour l'analyse.
    pub(crate) fn project_language(&self) -> String {
        if self.project.language.is_empty() {
            if self.analyze.language == "auto" { "fr".into() } else { self.analyze.language.into() }
        } else {
            self.project.language.clone()
        }
    }

    pub(crate) fn export_subtitles(&mut self, format: SubtitleFormat, names: bool) {
        let Some(path) = rfd::FileDialog::new().add_filter(format.name(), &[format.extension()]).set_file_name(self.default_name(format.extension())).save_file() else { return };
        match std::fs::write(&path, format.write(&self.project, &WriteOptions { speaker_names: names, ..Default::default() })) {
            Ok(()) => self.info(&format!("Sous-titres exportés : {}", path.file_name().unwrap_or_default().to_string_lossy())),
            Err(e) => self.error(&format!("Échec de l'export des sous-titres : {e}")),
        }
    }

    pub(crate) fn poll_job(&mut self) {
        let Some(job) = &self.job else { return };
        let Some(result) = job.take_result() else { return };
        let job = self.job.take().unwrap();
        let secs = job.started.elapsed().as_secs_f32();
        let output = match result {
            Ok(o) => o,
            Err(JobError::Cancelled) => return self.info(&format!("{} annulé.", job.title)),
            Err(JobError::Failed(e)) => return self.error(&format!("{} : {e}", job.title)),
        };
        match (job.kind, output) {
            (JobKind::Analyze { range }, JobOutput::Project(new)) => {
                self.snapshot();
                self.merge_analysis(new, range);
                let words: usize = self.project.lines.iter().map(|l| l.words.len()).sum();
                self.info(&format!("Analyse terminée ({}) : {} répliques, {words} mots, {} locuteurs.", human_secs(secs), self.project.lines.len(), self.project.speakers.len()));
            }
            (JobKind::Speakers, JobOutput::Project(new)) | (JobKind::Realign, JobOutput::Project(new)) => {
                // Le résultat ne vaut que si le texte n'a pas changé entre-temps.
                let same = new.lines.len() == self.project.lines.len() && new.lines.iter().zip(&self.project.lines).all(|(a, b)| a.words.len() == b.words.len());
                if !same {
                    return self.error("Le projet a été modifié pendant le traitement : relancez-le.");
                }
                self.snapshot();
                self.project.lines = new.lines;
                self.project.speakers = new.speakers;
                self.sel = self.sel.clamp(&self.project);
                self.info(&format!("Terminé ({}) : {} locuteurs, {} répliques.", human_secs(secs), self.project.speakers.len(), self.project.lines.len()));
            }
            (JobKind::Export { outputs }, _) => {
                let names = outputs.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).collect::<Vec<_>>().join(", ");
                self.info(&format!("Export terminé ({}) : {names}", human_secs(secs)));
            }
            (JobKind::Stem { output }, _) => {
                self.info(&format!("Piste enregistrée ({}) : {}", human_secs(secs), output.file_name().unwrap_or_default().to_string_lossy()));
            }
            (JobKind::OpenUrl, JobOutput::File(path)) => {
                self.info(&format!("Vidéo téléchargée : {}", path.file_name().unwrap_or_default().to_string_lossy()));
                self.open_media(&path);
            }
            (JobKind::Models, _) => self.info("Modèles prêts : l'analyse fonctionne désormais hors ligne."),
            _ => {}
        }
    }

    pub(crate) fn merge_analysis(&mut self, new: Project, range: Option<(f64, f64)>) {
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
}
