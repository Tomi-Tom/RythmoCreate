//! Accès aux médias via ffmpeg : informations (ffprobe), audio, changements de plan.

pub mod audio;
pub mod cuts;
pub mod sources;

pub use audio::AudioSource;
pub use cuts::detect_cuts;

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::Path;
use std::process::Command;

/// Nom des binaires ffmpeg (surchargeable par variables d'environnement, utile pour une version embarquée).
/// Options à placer avant chaque `-i` d'un média : seuls les fichiers locaux et les tubes sont
/// lisibles. Un fichier piégé (playlist déguisée, flux référencé…) ne peut donc pas faire
/// contacter un serveur par ffmpeg.
pub const SAFE_INPUT: [&str; 2] = ["-protocol_whitelist", "file,pipe"];

pub fn ffmpeg_bin() -> String {
    tool("RYTHMO_FFMPEG", "ffmpeg")
}
pub fn ffprobe_bin() -> String {
    tool("RYTHMO_FFPROBE", "ffprobe")
}

/// Localise un outil externe : variable d'environnement, puis copie fournie avec le logiciel
/// (à côté de l'exécutable, ou dans `tools/`), sinon le `PATH` du système.
pub fn tool(env: &str, name: &str) -> String {
    if let Ok(p) = std::env::var(env) {
        return p;
    }
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
        for candidate in [dir.join(&file), dir.join("tools").join(&file)] {
            if candidate.is_file() {
                return candidate.to_string_lossy().into_owned();
            }
        }
    }
    name.to_string()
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
        .args(SAFE_INPUT)
        .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name,width,height,r_frame_rate:stream_tags=language,title:format=duration", "-of", "json"])
        .arg(path)
        .output()
        .context("impossible de lancer ffprobe (est-il installé ?)")?;
    if !out.status.success() {
        bail!("ffprobe a échoué : {}", String::from_utf8_lossy(&out.stderr));
    }
    let p: Probe = serde_json::from_slice(&out.stdout)?;
    // Les fichiers audio seuls sont acceptés (dimensions nulles) ; il faut au moins une piste.
    let v = p.streams.iter().find(|s| s.codec_type == "video");
    if v.is_none() && !p.streams.iter().any(|s| s.codec_type == "audio") {
        bail!("ni piste vidéo ni piste audio dans ce fichier");
    }
    let (num, den) = v
        .and_then(|v| v.r_frame_rate.as_deref())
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
        width: v.and_then(|v| v.width).unwrap_or(0),
        height: v.and_then(|v| v.height).unwrap_or(0),
        fps_num: num,
        fps_den: den,
        duration: p.format.duration.and_then(|d| d.parse().ok()).unwrap_or(0.0),
        audio,
    })
}
