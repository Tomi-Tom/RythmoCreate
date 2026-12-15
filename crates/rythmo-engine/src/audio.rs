//! Extraction audio : piste choisie → PCM f32 mono 16 kHz (format attendu par Whisper).

use crate::media::ffmpeg_bin;
use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::Command;

pub const SAMPLE_RATE: u32 = 16_000;

/// Extrait la piste audio `track` (index parmi les pistes audio) sur `[start, start+duration]`.
pub fn extract_pcm(media: &Path, track: usize, start: f64, duration: Option<f64>) -> Result<Vec<f32>> {
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-v", "error", "-nostdin"]);
    if start > 0.0 {
        cmd.args(["-ss", &start.to_string()]);
    }
    if let Some(d) = duration {
        cmd.args(["-t", &d.to_string()]);
    }
    cmd.arg("-i").arg(media);
    cmd.args(["-map", &format!("0:a:{track}"), "-ac", "1", "-ar", &SAMPLE_RATE.to_string(), "-f", "f32le", "pipe:1"]);
    let out = cmd.output().context("impossible de lancer ffmpeg")?;
    if !out.status.success() {
        bail!("extraction audio échouée : {}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(out
        .stdout
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect())
}
