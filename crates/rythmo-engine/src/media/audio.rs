//! Extraction audio : une piste d'un média, sur un intervalle, au format voulu.

use super::{ffmpeg_bin, probe};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Fréquence attendue par les modèles de parole.
pub const SAMPLE_RATE: u32 = 16_000;

/// Une piste audio d'un média, éventuellement restreinte à un intervalle.
#[derive(Debug, Clone)]
pub struct AudioSource {
    pub media: PathBuf,
    /// Index parmi les pistes audio (`0:a:N`).
    pub track: usize,
    /// Début (s) dans le média.
    pub start: f64,
    /// Durée (s) ; `None` = jusqu'à la fin.
    pub duration: Option<f64>,
}

impl AudioSource {
    pub fn new(media: impl Into<PathBuf>, track: usize) -> Self {
        AudioSource { media: media.into(), track, start: 0.0, duration: None }
    }

    pub fn range(mut self, start: f64, duration: Option<f64>) -> Self {
        self.start = start;
        self.duration = duration;
        self
    }

    /// Durée réelle couverte (s).
    pub fn seconds(&self) -> Result<f64> {
        Ok(match self.duration {
            Some(d) => d,
            None => (probe(&self.media)?.duration - self.start).max(0.0),
        })
    }

    /// Commande ffmpeg produisant du PCM f32 little-endian sur la sortie standard.
    pub fn command(&self, rate: u32, channels: u16) -> Command {
        let mut cmd = Command::new(ffmpeg_bin());
        cmd.args(["-v", "error", "-nostdin"]);
        if self.start > 0.0 {
            cmd.args(["-ss", &format!("{:.3}", self.start)]);
        }
        if let Some(d) = self.duration {
            cmd.args(["-t", &format!("{d:.3}")]);
        }
        cmd.args(super::SAFE_INPUT).arg("-i").arg(&self.media);
        cmd.args(["-map", &format!("0:a:{}", self.track), "-ac", &channels.to_string(), "-ar", &rate.to_string(), "-f", "f32le", "pipe:1"]);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        cmd
    }

    /// PCM mono 16 kHz (format des modèles de parole).
    pub fn pcm16k(&self) -> Result<Vec<f32>> {
        let out = self.command(SAMPLE_RATE, 1).output().context("impossible de lancer ffmpeg")?;
        if !out.status.success() {
            bail!("extraction audio échouée : {}", String::from_utf8_lossy(&out.stderr));
        }
        Ok(out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
    }
}

/// Raccourci : PCM mono 16 kHz de la piste `track` sur `[start, start+duration]`.
pub fn extract_pcm(media: &Path, track: usize, start: f64, duration: Option<f64>) -> Result<Vec<f32>> {
    AudioSource::new(media, track).range(start, duration).pcm16k()
}
