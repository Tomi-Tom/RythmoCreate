//! Modèles téléchargés une seule fois (Hugging Face, public, sans compte) puis utilisés hors ligne.

use anyhow::{bail, Context, Result};
use std::io::{Read, Write};
use std::path::PathBuf;

/// Modèles Whisper proposés (quantifiés, format ggml de whisper.cpp).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhisperModel {
    Base,
    Small,
    Medium,
    LargeV3Turbo,
}

impl WhisperModel {
    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "base" => Self::Base,
            "small" => Self::Small,
            "medium" => Self::Medium,
            "large-v3-turbo" | "turbo" | "large" => Self::LargeV3Turbo,
            _ => bail!("modèle inconnu « {s} » (base, small, medium, large-v3-turbo)"),
        })
    }
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Base => "ggml-base-q5_1.bin",
            Self::Small => "ggml-small-q5_1.bin",
            Self::Medium => "ggml-medium-q5_0.bin",
            Self::LargeV3Turbo => "ggml-large-v3-turbo-q5_0.bin",
        }
    }
    pub fn url(self) -> String {
        format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}", self.file_name())
    }
}

pub const VAD_FILE: &str = "ggml-silero-v5.1.2.bin";
pub const VAD_URL: &str = "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin";

/// Dossier des modèles : `$RYTHMO_MODELS` ou le dossier de données utilisateur.
pub fn models_dir() -> PathBuf {
    if let Ok(d) = std::env::var("RYTHMO_MODELS") {
        return PathBuf::from(d);
    }
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("RythmoCreate").join("models")
}

/// Renvoie le chemin local du fichier, en le téléchargeant si besoin.
/// `progress(octets_reçus, total)` informe de l'avancée.
pub fn ensure(file: &str, url: &str, mut progress: impl FnMut(u64, u64)) -> Result<PathBuf> {
    let dir = models_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(file);
    if path.exists() {
        return Ok(path);
    }
    let resp = ureq::get(url).call().with_context(|| format!("téléchargement de {url}"))?;
    let total: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let tmp = dir.join(format!("{file}.part"));
    let mut out = std::fs::File::create(&tmp)?;
    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        done += n as u64;
        progress(done, total);
    }
    out.flush()?;
    drop(out);
    if total > 0 && done != total {
        bail!("téléchargement incomplet ({done}/{total} octets)");
    }
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Environnement onnxruntime partagé (un seul est autorisé par processus).
pub fn ort_env() -> Result<&'static ort::environment::Environment> {
    static ENV: std::sync::OnceLock<ort::environment::Environment> = std::sync::OnceLock::new();
    if let Some(e) = ENV.get() {
        return Ok(e);
    }
    let env = ort::init().with_name("rythmo").build().map_err(|e| anyhow::anyhow!("onnxruntime : {e}"))?;
    Ok(ENV.get_or_init(|| env))
}
