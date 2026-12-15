//! Informations sur un média via `ffprobe`.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::Path;
use std::process::Command;

/// Nom des binaires ffmpeg (surchargeable par variables d'environnement, utile pour une version embarquée).
pub fn ffmpeg_bin() -> String {
    std::env::var("RYTHMO_FFMPEG").unwrap_or_else(|_| "ffmpeg".into())
}
pub fn ffprobe_bin() -> String {
    std::env::var("RYTHMO_FFPROBE").unwrap_or_else(|_| "ffprobe".into())
}

#[derive(Debug, Clone)]
pub struct AudioTrack {
    /// Index parmi les pistes audio (`0:a:N`).
    pub index: usize,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MediaInfo {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub duration: f64,
    pub audio: Vec<AudioTrack>,
}

impl MediaInfo {
    pub fn fps(&self) -> f64 {
        self.fps_num as f64 / self.fps_den.max(1) as f64
    }
}

#[derive(Deserialize)]
struct Probe {
    streams: Vec<ProbeStream>,
    format: ProbeFormat,
}
#[derive(Deserialize)]
struct ProbeStream {
    codec_type: String,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    #[serde(default)]
    tags: std::collections::HashMap<String, String>,
}
#[derive(Deserialize)]
struct ProbeFormat {
    duration: Option<String>,
}

pub fn probe(path: &Path) -> Result<MediaInfo> {
    let out = Command::new(ffprobe_bin())
        .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name,width,height,r_frame_rate:stream_tags=language,title:format=duration", "-of", "json"])
        .arg(path)
        .output()
        .context("impossible de lancer ffprobe (est-il installé ?)")?;
    if !out.status.success() {
        bail!("ffprobe a échoué : {}", String::from_utf8_lossy(&out.stderr));
    }
    let p: Probe = serde_json::from_slice(&out.stdout)?;
    let v = p.streams.iter().find(|s| s.codec_type == "video").context("aucune piste vidéo")?;
    let (num, den) = v
        .r_frame_rate
        .as_deref()
        .and_then(|r| r.split_once('/'))
        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        .unwrap_or((25, 1));
    let audio = p
        .streams
        .iter()
        .filter(|s| s.codec_type == "audio")
        .enumerate()
        .map(|(i, s)| AudioTrack {
            index: i,
            codec: s.codec_name.clone().unwrap_or_default(),
            language: s.tags.get("language").cloned(),
            title: s.tags.get("title").cloned(),
        })
        .collect();
    Ok(MediaInfo {
        width: v.width.unwrap_or(1920),
        height: v.height.unwrap_or(1080),
        fps_num: num,
        fps_den: den,
        duration: p.format.duration.and_then(|d| d.parse().ok()).unwrap_or(0.0),
        audio,
    })
}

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
    cmd.arg("-i").arg(path).args(["-an", "-sn", "-vf", &format!("scale=256:-2,scdet=threshold={threshold}"), "-f", "null", "-"]);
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
