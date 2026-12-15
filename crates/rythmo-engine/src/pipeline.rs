//! Chaîne d'analyse complète : audio → transcription → alignement → plans.
//! Utilisée par la CLI et par l'application.

use crate::align::{model_for, Aligner};
use crate::audio;
use crate::media::{detect_cuts, probe};
use crate::separate::{isolate_voices, Separator};
use crate::models::WhisperModel;
use crate::speakers::{diarize, SpeakerModel};
use crate::transcribe::{transcribe, Progress, TranscribeOptions};
use anyhow::{bail, Result};
use rythmo_core::Project;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AnalyzeOptions {
    pub media: PathBuf,
    pub audio_track: usize,
    /// Code langue ou `None` (auto).
    pub language: Option<String>,
    pub model: WhisperModel,
    pub start: f64,
    pub duration: Option<f64>,
    pub use_gpu: bool,
    pub align: bool,
    pub cuts: bool,
    /// Identifier les locuteurs.
    pub speakers: bool,
    /// Isoler les voix (retirer musique et bruitages) avant la transcription.
    pub isolate_voices: bool,
    /// Nombre de locuteurs imposé (`None` = estimation automatique).
    pub num_speakers: Option<usize>,
}

impl Default for AnalyzeOptions {
    fn default() -> Self {
        AnalyzeOptions {
            media: PathBuf::new(),
            audio_track: 0,
            language: Some("fr".into()),
            model: WhisperModel::LargeV3Turbo,
            start: 0.0,
            duration: None,
            use_gpu: true,
            align: true,
            cuts: true,
            speakers: true,
            isolate_voices: false,
            num_speakers: None,
        }
    }
}

/// Étape en cours, avec avancée dans [0, 1] quand elle est connue.
#[derive(Debug, Clone)]
pub enum Stage {
    ExtractAudio,
    Isolate { fraction: f32 },
    Download { file: String, fraction: f32 },
    DetectSpeech,
    Transcribe { fraction: f32 },
    Align { fraction: f32 },
    Speakers { fraction: f32 },
    Cuts,
}

impl Stage {
    pub fn label(&self) -> String {
        match self {
            Stage::ExtractAudio => "Extraction de l'audio…".into(),
            Stage::Isolate { fraction } => format!("Isolation des voix ({:.0} %)", fraction * 100.0),
            Stage::Download { file, fraction } => format!("Téléchargement du modèle {file} ({:.0} %)", fraction * 100.0),
            Stage::DetectSpeech => "Détection de la parole…".into(),
            Stage::Transcribe { fraction } => format!("Transcription ({:.0} %)", fraction * 100.0),
            Stage::Align { fraction } => format!("Calage mot par mot ({:.0} %)", fraction * 100.0),
            Stage::Speakers { fraction } => format!("Identification des locuteurs ({:.0} %)", fraction * 100.0),
            Stage::Cuts => "Détection des changements de plan…".into(),
        }
    }
    pub fn fraction(&self) -> Option<f32> {
        match self {
            Stage::Download { fraction, .. } | Stage::Transcribe { fraction } | Stage::Align { fraction } | Stage::Speakers { fraction } | Stage::Isolate { fraction } => Some(*fraction),
            _ => None,
        }
    }
}

/// Analyse un média. `progress` renvoie `false` pour annuler.
pub fn analyze(opts: &AnalyzeOptions, mut progress: impl FnMut(Stage) -> bool) -> Result<Project> {
    let mut cancelled = false;
    let mut report = |s: Stage| {
        if !progress(s) {
            cancelled = true;
        }
        !cancelled
    };
    if !report(Stage::ExtractAudio) {
        bail!("annulé");
    }
    let pcm = if opts.isolate_voices {
        let threads = std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4);
        let mut sep = Separator::load(threads, opts.use_gpu, |done, total| {
            report(Stage::Download { file: crate::separate::MODEL_FILE.into(), fraction: frac(done, total) });
        })?;
        let total = match opts.duration {
            Some(d) => d,
            None => (probe(&opts.media)?.duration - opts.start).max(0.0),
        };
        isolate_voices(&mut sep, &opts.media, opts.audio_track, opts.start, opts.duration, total, |done, total| {
            report(Stage::Isolate { fraction: (done / total.max(1e-6)).min(1.0) as f32 })
        })?
    } else {
        audio::extract_pcm(&opts.media, opts.audio_track, opts.start, opts.duration)?
    };
    let topts = TranscribeOptions {
        model: opts.model,
        language: opts.language.clone(),
        offset: opts.start,
        use_gpu: opts.use_gpu,
        ..Default::default()
    };
    let mut project = transcribe(&pcm, &topts, |ev| match ev {
        Progress::Download { file, done, total } => report(Stage::Download { file, fraction: frac(done, total) }),
        Progress::Vad => report(Stage::DetectSpeech),
        Progress::Chunk { index, count } => report(Stage::Transcribe { fraction: index as f32 / count.max(1) as f32 }),
    })?;
    project.media = opts.media.to_string_lossy().into();

    if opts.align && model_for(&project.language).is_some() {
        let threads = std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4);
        let mut aligner = Aligner::load(&project.language, threads, opts.use_gpu, |file, done, total| {
            report(Stage::Download { file: file.into(), fraction: frac(done, total) });
        })?;
        aligner.align_project(&mut project, &pcm, opts.start, |i, n| report(Stage::Align { fraction: i as f32 / n.max(1) as f32 }))?;
    }
    if opts.speakers && project.lines.len() > 1 {
        let threads = std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4);
        let mut model = SpeakerModel::load(threads, |done, total| {
            report(Stage::Download { file: crate::speakers::MODEL_FILE.into(), fraction: frac(done, total) });
        })?;
        diarize(&mut project, &mut model, &pcm, opts.start, opts.num_speakers, |i, n| report(Stage::Speakers { fraction: i as f32 / n.max(1) as f32 }))?;
    }
    if opts.cuts {
        if !report(Stage::Cuts) {
            bail!("annulé");
        }
        project.cuts = detect_cuts(&opts.media, opts.start, opts.duration, 10.0)?;
    }
    Ok(project)
}

fn frac(done: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        done as f32 / total as f32
    }
}
