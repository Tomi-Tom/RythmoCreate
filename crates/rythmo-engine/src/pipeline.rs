//! Chaîne d'analyse : assemble les étapes (isolation → transcription → calage → locuteurs → plans).
//! Utilisée par la CLI et par l'application.

use crate::media::{detect_cuts, AudioSource};
use crate::models::{default_threads, WhisperModel};
use crate::stages::align::{self, Aligner};
use crate::stages::separate::Separator;
use crate::stages::speakers::SpeakerModel;
use crate::stages::transcribe::WhisperTranscriber;
use crate::stages::{SpeakerIdentifier, Transcriber, VoiceIsolator, WordAligner};
use crate::task::Task;
use anyhow::Result;
use rythmo_core::Project;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AnalyzeOptions {
    pub media: PathBuf,
    pub audio_track: usize,
    /// Code langue ou `None` (détection automatique).
    pub language: Option<String>,
    pub model: WhisperModel,
    pub start: f64,
    pub duration: Option<f64>,
    pub use_gpu: bool,
    /// Isoler les voix (retirer musique et bruitages) avant la transcription.
    pub isolate_voices: bool,
    /// Caler chaque mot précisément (alignement forcé).
    pub align: bool,
    /// Identifier les locuteurs.
    pub speakers: bool,
    /// Nombre de locuteurs imposé (`None` = estimation automatique).
    pub num_speakers: Option<usize>,
    /// Détecter les changements de plan.
    pub cuts: bool,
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
            isolate_voices: false,
            align: true,
            speakers: true,
            num_speakers: None,
            cuts: true,
        }
    }
}

impl AnalyzeOptions {
    pub fn source(&self) -> AudioSource {
        AudioSource::new(&self.media, self.audio_track).range(self.start, self.duration)
    }
}

/// Audio de travail (mono 16 kHz), éventuellement débarrassé de la musique.
fn speech_audio(source: &AudioSource, isolate: bool, use_gpu: bool, task: &mut Task) -> Result<Vec<f32>> {
    if isolate {
        Separator::load(default_threads(), use_gpu, task)?.isolate(source, task)
    } else {
        task.step("Extraction de l'audio…", None)?;
        source.pcm16k()
    }
}

/// Analyse complète d'un média.
pub fn analyze(opts: &AnalyzeOptions, task: &mut Task) -> Result<Project> {
    let threads = default_threads();
    let source = opts.source();
    let pcm = speech_audio(&source, opts.isolate_voices, opts.use_gpu, task)?;

    // Chaque modèle est libéré avant de charger le suivant (mémoire).
    let (mut lines, language) = {
        let mut tr = WhisperTranscriber::load(opts.model, opts.language.clone(), threads, opts.use_gpu, task)?;
        let lines = tr.transcribe(&pcm, opts.start, task)?;
        (lines, tr.language().unwrap_or_default())
    };
    if opts.align && align::supports(&language) {
        Aligner::load(&language, threads, opts.use_gpu, task)?.align(&mut lines, &pcm, opts.start, task)?;
    }

    let mut project = Project { media: opts.media.to_string_lossy().into(), language, ..Default::default() };
    project.add_speaker("Locuteur 1");
    project.lines = lines;
    project.normalize();

    if opts.speakers && project.lines.len() > 1 {
        let mut model = SpeakerModel::load(threads, opts.use_gpu, task)?;
        identify_into(&mut project, &mut model, &pcm, opts.start, opts.num_speakers, task)?;
    }
    if opts.cuts {
        task.step("Détection des changements de plan…", None)?;
        project.cuts = detect_cuts(&opts.media, opts.start, opts.duration, 10.0)?;
    }
    Ok(project)
}

/// Réidentifie les locuteurs d'un projet existant (texte et timing inchangés).
pub fn identify_speakers(project: &mut Project, audio_track: usize, num: Option<usize>, use_gpu: bool, task: &mut Task) -> Result<usize> {
    task.step("Extraction de l'audio…", None)?;
    let pcm = AudioSource::new(&project.media, audio_track).pcm16k()?;
    let mut model = SpeakerModel::load(default_threads(), use_gpu, task)?;
    identify_into(project, &mut model, &pcm, 0.0, num, task)?;
    Ok(project.speakers.len())
}

/// Découpe aux changements de voix, identifie, puis recolle les morceaux d'une même réplique
/// d'origine attribués à la même voix.
fn identify_into(project: &mut Project, model: &mut impl SpeakerIdentifier, pcm: &[f32], offset: f64, num: Option<usize>, task: &mut Task) -> Result<()> {
    let pieces = model.segment(&project.lines, pcm, offset, task)?;
    let lines: Vec<_> = pieces.iter().map(|(_, l)| l.clone()).collect();
    let labels = model.identify(&lines, pcm, offset, num, task)?;
    let mut merged: Vec<rythmo_core::Line> = Vec::new();
    let mut merged_labels: Vec<usize> = Vec::new();
    let mut last_origin = usize::MAX;
    for ((origin, line), label) in pieces.into_iter().zip(labels) {
        if origin == last_origin && merged_labels.last() == Some(&label) {
            merged.last_mut().unwrap().words.extend(line.words);
        } else {
            merged.push(line);
            merged_labels.push(label);
        }
        last_origin = origin;
    }
    project.lines = merged;
    project.apply_speaker_labels(&merged_labels);
    Ok(())
}

/// Produit une piste sans voix (musique + bruitages) ou avec les voix seules (FLAC stéréo).
pub fn write_stem(source: &AudioSource, stem: crate::stages::separate::Stem, out: &std::path::Path, use_gpu: bool, task: &mut Task) -> Result<()> {
    Separator::load(default_threads(), use_gpu, task)?.write_stem(source, stem, out, task)
}

/// Recale uniquement les répliques comprises dans [from, to] (n'extrait que l'audio utile).
pub fn realign_range(project: &mut Project, from: f64, to: f64, audio_track: usize, use_gpu: bool, task: &mut Task) -> Result<usize> {
    if !align::supports(&project.language) {
        anyhow::bail!("pas de modèle de calage pour la langue « {} »", project.language);
    }
    let idx: Vec<usize> = (0..project.lines.len()).filter(|&i| project.lines[i].end() >= from && project.lines[i].start() <= to).collect();
    let (Some(&first), Some(&last)) = (idx.first(), idx.last()) else { return Ok(0) };
    // Marge autour des répliques, sans déborder sur les voisines.
    let start = (project.lines[first].start() - 1.0).max(0.0);
    let end = project.lines[last].end() + 1.0;
    task.step("Extraction de l'audio…", None)?;
    let pcm = AudioSource::new(&project.media, audio_track).range(start, Some(end - start)).pcm16k()?;
    Aligner::load(&project.language, default_threads(), use_gpu, task)?.align(&mut project.lines[first..=last], &pcm, start, task)?;
    project.normalize();
    Ok(idx.len())
}

/// Recale les mots d'un projet existant (après import de sous-titres ou corrections).
pub fn realign(project: &mut Project, audio_track: usize, use_gpu: bool, task: &mut Task) -> Result<()> {
    if !align::supports(&project.language) {
        anyhow::bail!("pas de modèle de calage pour la langue « {} »", project.language);
    }
    task.step("Extraction de l'audio…", None)?;
    let pcm = AudioSource::new(&project.media, audio_track).pcm16k()?;
    Aligner::load(&project.language, default_threads(), use_gpu, task)?.align(&mut project.lines, &pcm, 0.0, task)?;
    project.normalize();
    Ok(())
}
