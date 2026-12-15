//! Catalogue des modèles : téléchargés une seule fois (sources publiques, sans compte), puis hors ligne.
//!
//! Ajouter un modèle = ajouter une entrée `ModelSpec` ici ; le téléchargement, le cache et
//! l'affichage dans l'application sont génériques.

use crate::task::Task;
use anyhow::{anyhow, bail, Context, Result};
use std::io::{Read, Write};
use std::path::PathBuf;

/// À quoi sert un modèle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Transcription,
    Vad,
    Alignment,
    Speakers,
    VoiceIsolation,
}

impl Purpose {
    pub fn label(self) -> &'static str {
        match self {
            Purpose::Transcription => "Transcription",
            Purpose::Vad => "Détection de parole",
            Purpose::Alignment => "Calage mot par mot",
            Purpose::Speakers => "Identification des locuteurs",
            Purpose::VoiceIsolation => "Isolation des voix",
        }
    }
}

/// Description d'un modèle téléchargeable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    /// Identifiant stable (utilisé en configuration).
    pub id: &'static str,
    /// Nom lisible.
    pub name: &'static str,
    /// Nom du fichier dans le cache local.
    pub file: &'static str,
    /// Adresse de téléchargement (révision figée quand c'est possible).
    pub url: &'static str,
    /// Taille approximative (octets), pour l'affichage.
    pub size: u64,
    pub license: &'static str,
    pub purpose: Purpose,
    /// Langue si le modèle est propre à une langue.
    pub language: Option<&'static str>,
}

const MB: u64 = 1_000_000;

pub const WHISPER_BASE: ModelSpec = ModelSpec { id: "whisper-base", name: "Whisper Base", file: "ggml-base-q5_1.bin", url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin", size: 60 * MB, license: "MIT", purpose: Purpose::Transcription, language: None };
pub const WHISPER_SMALL: ModelSpec = ModelSpec { id: "whisper-small", name: "Whisper Small", file: "ggml-small-q5_1.bin", url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin", size: 190 * MB, license: "MIT", purpose: Purpose::Transcription, language: None };
pub const WHISPER_MEDIUM: ModelSpec = ModelSpec { id: "whisper-medium", name: "Whisper Medium", file: "ggml-medium-q5_0.bin", url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium-q5_0.bin", size: 540 * MB, license: "MIT", purpose: Purpose::Transcription, language: None };
pub const WHISPER_TURBO: ModelSpec = ModelSpec { id: "whisper-large-v3-turbo", name: "Whisper Large v3 Turbo", file: "ggml-large-v3-turbo-q5_0.bin", url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin", size: 550 * MB, license: "MIT", purpose: Purpose::Transcription, language: None };

pub const SILERO_VAD: ModelSpec = ModelSpec { id: "silero-vad", name: "Silero VAD 5.1.2", file: "ggml-silero-v5.1.2.bin", url: "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin", size: 1 * MB, license: "MIT", purpose: Purpose::Vad, language: None };

pub const ALIGN_FR: ModelSpec = ModelSpec { id: "wav2vec2-fr", name: "wav2vec2 XLSR-53 français (int8)", file: "wav2vec2-fr-xlsr53-int8.onnx", url: "https://huggingface.co/XDcobra/wav2vec2-large-xlsr-53-french-ONNX/resolve/3c0b587393628693a0188aef25d29d6212dc8130/onnx/model_int8.onnx", size: 355 * MB, license: "Apache-2.0", purpose: Purpose::Alignment, language: Some("fr") };
pub const ALIGN_FR_VOCAB: ModelSpec = ModelSpec { id: "wav2vec2-fr-vocab", name: "Vocabulaire wav2vec2 français", file: "wav2vec2-fr-xlsr53-vocab.json", url: "https://huggingface.co/XDcobra/wav2vec2-large-xlsr-53-french-ONNX/resolve/3c0b587393628693a0188aef25d29d6212dc8130/vocab.json", size: 1_000, license: "Apache-2.0", purpose: Purpose::Alignment, language: Some("fr") };
pub const ALIGN_EN: ModelSpec = ModelSpec { id: "wav2vec2-en", name: "wav2vec2 Base 960h anglais (int8)", file: "wav2vec2-en-base960h-int8.onnx", url: "https://huggingface.co/onnx-community/wav2vec2-base-960h-ONNX/resolve/729c1a6730fb549c20a1c73a3d3f96f11020225e/onnx/model_quantized.onnx", size: 95 * MB, license: "Apache-2.0", purpose: Purpose::Alignment, language: Some("en") };
pub const ALIGN_EN_VOCAB: ModelSpec = ModelSpec { id: "wav2vec2-en-vocab", name: "Vocabulaire wav2vec2 anglais", file: "wav2vec2-en-base960h-vocab.json", url: "https://huggingface.co/onnx-community/wav2vec2-base-960h-ONNX/resolve/729c1a6730fb549c20a1c73a3d3f96f11020225e/vocab.json", size: 1_000, license: "Apache-2.0", purpose: Purpose::Alignment, language: Some("en") };

pub const SPEAKER_RESNET34: ModelSpec = ModelSpec { id: "wespeaker-resnet34", name: "WeSpeaker ResNet34-LM (VoxCeleb)", file: "wespeaker-voxceleb-resnet34-lm.onnx", url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx", size: 27 * MB, license: "Apache-2.0", purpose: Purpose::Speakers, language: None };

pub const UVR_VOC_FT: ModelSpec = ModelSpec { id: "uvr-mdx-voc-ft", name: "UVR MDX-Net Voc FT", file: "uvr-mdx-net-voc-ft.onnx", url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/source-separation-models/UVR-MDX-NET-Voc_FT.onnx", size: 67 * MB, license: "MIT", purpose: Purpose::VoiceIsolation, language: None };

/// Tous les modèles connus.
pub const CATALOG: &[ModelSpec] = &[WHISPER_TURBO, WHISPER_MEDIUM, WHISPER_SMALL, WHISPER_BASE, SILERO_VAD, ALIGN_FR, ALIGN_FR_VOCAB, ALIGN_EN, ALIGN_EN_VOCAB, SPEAKER_RESNET34, UVR_VOC_FT];

/// Modèles Whisper proposés (quantifiés, format ggml de whisper.cpp).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhisperModel {
    Base,
    Small,
    Medium,
    LargeV3Turbo,
}

impl WhisperModel {
    pub const ALL: [WhisperModel; 4] = [WhisperModel::LargeV3Turbo, WhisperModel::Medium, WhisperModel::Small, WhisperModel::Base];

    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "base" => Self::Base,
            "small" => Self::Small,
            "medium" => Self::Medium,
            "large-v3-turbo" | "turbo" | "large" => Self::LargeV3Turbo,
            _ => bail!("modèle inconnu « {s} » (base, small, medium, large-v3-turbo)"),
        })
    }

    pub fn spec(self) -> ModelSpec {
        match self {
            Self::Base => WHISPER_BASE,
            Self::Small => WHISPER_SMALL,
            Self::Medium => WHISPER_MEDIUM,
            Self::LargeV3Turbo => WHISPER_TURBO,
        }
    }
}

/// Modèles d'alignement (modèle + vocabulaire) pour une langue.
pub fn alignment_for(lang: &str) -> Option<(ModelSpec, ModelSpec)> {
    match lang {
        "fr" => Some((ALIGN_FR, ALIGN_FR_VOCAB)),
        "en" => Some((ALIGN_EN, ALIGN_EN_VOCAB)),
        _ => None,
    }
}

/// Dossier des modèles : `$RYTHMO_MODELS` ou le dossier de données utilisateur.
pub fn models_dir() -> PathBuf {
    if let Ok(d) = std::env::var("RYTHMO_MODELS") {
        return PathBuf::from(d);
    }
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("RythmoCreate").join("models")
}

impl ModelSpec {
    pub fn path(&self) -> PathBuf {
        models_dir().join(self.file)
    }

    pub fn is_downloaded(&self) -> bool {
        self.path().exists()
    }

    /// Chemin local du modèle, téléchargé au besoin (progression et annulation via `task`).
    pub fn ensure(&self, task: &mut Task) -> Result<PathBuf> {
        let path = self.path();
        if path.exists() {
            return Ok(path);
        }
        std::fs::create_dir_all(models_dir())?;
        let label = format!("Téléchargement : {}", self.name);
        task.step(&label, Some(0.0))?;
        let resp = ureq::get(self.url).call().with_context(|| format!("téléchargement de {}", self.url))?;
        let total: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
        let tmp = models_dir().join(format!("{}.part", self.file));
        let mut out = std::fs::File::create(&tmp)?;
        let mut reader = resp.into_reader();
        let mut buf = vec![0u8; 1 << 16];
        let (mut done, mut last) = (0u64, 0u64);
        let result: Result<()> = (|| {
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                done += n as u64;
                if done - last > 1 << 20 {
                    last = done;
                    task.step(&label, (total > 0).then(|| done as f32 / total as f32))?;
                }
            }
            out.flush()?;
            if total > 0 && done != total {
                bail!("téléchargement incomplet ({done}/{total} octets)");
            }
            Ok(())
        })();
        drop(out);
        if let Err(e) = result {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        std::fs::rename(&tmp, &path)?;
        Ok(path)
    }

    pub fn delete(&self) -> Result<()> {
        let p = self.path();
        if p.exists() {
            std::fs::remove_file(p)?;
        }
        Ok(())
    }
}

/// Environnement onnxruntime partagé (un seul est autorisé par processus).
pub fn ort_env() -> Result<&'static ort::environment::Environment> {
    static ENV: std::sync::OnceLock<ort::environment::Environment> = std::sync::OnceLock::new();
    if let Some(e) = ENV.get() {
        return Ok(e);
    }
    let env = ort::init().with_name("rythmo").build().map_err(|e| anyhow!("onnxruntime : {e}"))?;
    Ok(ENV.get_or_init(|| env))
}

/// Ouvre une session ONNX pour un modèle du catalogue (téléchargé au besoin).
pub fn onnx_session(spec: &ModelSpec, threads: usize, use_gpu: bool, task: &mut Task) -> Result<ort::session::Session> {
    let path = spec.ensure(task)?;
    let mut builder = ort::session::Session::builder(ort_env()?)
        .map_err(|e| anyhow!("{e}"))?
        .with_intra_threads(threads)
        .map_err(|e| anyhow!("{e}"))?;
    if use_gpu {
        #[cfg(feature = "cuda")]
        {
            builder = builder.with_execution_providers([ort::ep::CUDA::default().build()]).map_err(|e| anyhow!("{e}"))?;
        }
    }
    builder.commit_from_file(&path).map_err(|e| anyhow!("chargement de {} : {e}", spec.name))
}

/// Nombre de fils de calcul par défaut.
pub fn default_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_consistent() {
        let mut ids: Vec<_> = CATALOG.iter().map(|m| m.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len(), "identifiants en double");
        for m in CATALOG {
            assert!(m.url.starts_with("https://") && m.url.ends_with(m.url.rsplit('/').next().unwrap()));
        }
        assert_eq!(WhisperModel::Small.spec().file, "ggml-small-q5_1.bin");
    }
}
