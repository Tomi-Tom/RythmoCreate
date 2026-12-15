//! Étapes d'analyse, chacune derrière un trait : on peut brancher un autre moteur
//! (autre modèle de transcription, autre séparateur…) sans toucher au pipeline.
//!
//! Toutes les étapes travaillent sur du PCM mono 16 kHz dont l'instant 0 correspond à
//! `offset` secondes dans le média.

pub mod align;
pub mod separate;
pub mod speakers;
pub mod transcribe;

use crate::media::AudioSource;
use crate::task::Task;
use anyhow::Result;
use rythmo_core::Line;

/// Transcrit de la parole en répliques horodatées mot par mot.
pub trait Transcriber {
    /// Répliques produites (locuteur 0), triées dans le temps.
    fn transcribe(&mut self, pcm: &[f32], offset: f64, task: &mut Task) -> Result<Vec<Line>>;
}

/// Recale le début et la fin de chaque mot sur l'audio.
pub trait WordAligner {
    fn align(&mut self, lines: &mut [Line], pcm: &[f32], offset: f64, task: &mut Task) -> Result<AlignStats>;
}

/// Regroupe les répliques par voix.
pub trait SpeakerIdentifier {
    /// Découpe les répliques qui changent de voix en cours de route. Renvoie les morceaux avec
    /// l'indice de la réplique d'origine (par défaut : aucun découpage).
    fn segment(&mut self, lines: &[Line], _pcm: &[f32], _offset: f64, _task: &mut Task) -> Result<Vec<(usize, Line)>> {
        Ok(lines.iter().cloned().enumerate().collect())
    }

    /// Une étiquette de locuteur par réplique (0, 1, 2… dans l'ordre d'apparition).
    fn identify(&mut self, lines: &[Line], pcm: &[f32], offset: f64, num: Option<usize>, task: &mut Task) -> Result<Vec<usize>>;
}

/// Isole les voix d'une piste (retire musique et bruitages) ; renvoie du mono 16 kHz.
pub trait VoiceIsolator {
    fn isolate(&mut self, source: &AudioSource, task: &mut Task) -> Result<Vec<f32>>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct AlignStats {
    pub aligned: usize,
    pub skipped: usize,
}
