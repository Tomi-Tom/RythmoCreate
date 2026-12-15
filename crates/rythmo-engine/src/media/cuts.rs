//! Détection des changements de plan (filtre ffmpeg `scdet`).

use super::ffmpeg_bin;
use anyhow::{Context, Result};
use std::path::Path;
use std::process::Command;

/// Détecte les changements de plan (ffmpeg `scdet`) sur `[start, start+duration]`.
/// Renvoie des instants en secondes dans le film.
pub fn detect_cuts(path: &Path, start: f64, duration: Option<f64>, threshold: f32) -> Result<Vec<f64>> {
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-hide_banner", "-nostdin", "-v", "info"]);
    if start > 0.0 {
        cmd.args(["-ss", &start.to_string()]);
    }
    if let Some(d) = duration {
        cmd.args(["-t", &d.to_string()]);
    }
    // Image réduite : bien plus rapide, et suffisant pour repérer un changement de plan.
    cmd.args(super::SAFE_INPUT).arg("-i").arg(path).args(["-an", "-sn", "-vf", &format!("scale=256:-2,scdet=threshold={threshold}"), "-f", "null", "-"]);
    let out = cmd.output().context("impossible de lancer ffmpeg")?;
    let log = String::from_utf8_lossy(&out.stderr);
    let mut cuts: Vec<f64> = log
        .split("lavfi.scd.time:")
        .skip(1)
        .filter_map(|s| s.split_whitespace().next()?.trim_end_matches(',').parse::<f64>().ok())
        .map(|t| t + start)
        .collect();
    cuts.dedup_by(|a, b| (*a - *b).abs() < 0.2);
    Ok(cuts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_a_cut() {
        let dir = std::env::temp_dir().join(format!("rythmo-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("cut.mp4");
        let ok = Command::new(ffmpeg_bin())
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x240:d=2,format=yuv420p[a];color=red:s=320x240:d=2,format=yuv420p[b];[a][b]concat"])
            .arg(&f)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            eprintln!("ffmpeg indisponible, test ignoré");
            return;
        }
        let cuts = detect_cuts(&f, 0.0, None, 10.0).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(cuts.len(), 1, "{cuts:?}");
        assert!((cuts[0] - 2.0).abs() < 0.1);
    }
}
