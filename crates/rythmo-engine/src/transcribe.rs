//! Transcription Whisper locale avec horodatage mot par mot.
//!
//! 1. VAD Silero → zones de parole (pas de transcription des silences = pas d'hallucinations)
//! 2. Regroupement des zones en blocs ≤ ~28 s
//! 3. Whisper sur chaque bloc, horodatage des tokens par DTW → mots

use crate::audio::SAMPLE_RATE;
use crate::models::{self, WhisperModel};
use anyhow::{anyhow, Result};
use rythmo_core::{Line, Project, Word};
use whisper_rs::{
    DtwMode, DtwModelPreset, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters,
    WhisperVadContext, WhisperVadContextParams, WhisperVadParams,
};

#[derive(Debug, Clone)]
pub struct TranscribeOptions {
    pub model: WhisperModel,
    /// Code langue (« fr », « en »…) ou `None` pour détection automatique.
    pub language: Option<String>,
    /// Décalage (s) de l'audio fourni dans le film (si on transcrit un extrait).
    pub offset: f64,
    pub threads: usize,
    pub use_gpu: bool,
}

impl Default for TranscribeOptions {
    fn default() -> Self {
        TranscribeOptions {
            model: WhisperModel::LargeV3Turbo,
            language: Some("fr".into()),
            offset: 0.0,
            threads: std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4),
            use_gpu: true,
        }
    }
}

/// Évènements de progression.
pub enum Progress {
    Download { file: String, done: u64, total: u64 },
    Vad,
    Chunk { index: usize, count: usize },
}

/// Zone (en échantillons) à transcrire.
#[derive(Debug, Clone, Copy)]
struct Chunk {
    start: usize,
    end: usize,
}

const MAX_CHUNK_S: f64 = 28.0;
const MAX_GAP_S: f64 = 1.5;
const PAD_S: f64 = 0.25;

fn speech_chunks(vad_model: &str, pcm: &[f32], threads: usize) -> Result<Vec<Chunk>> {
    let mut cp = WhisperVadContextParams::new();
    cp.set_n_threads(threads as i32);
    let mut vad = WhisperVadContext::new(vad_model, cp).map_err(|e| anyhow!("VAD : {e:?}"))?;
    let mut vp = WhisperVadParams::new();
    vp.set_threshold(0.45);
    vp.set_min_silence_duration(250);
    vp.set_speech_pad(120);
    vp.set_max_speech_duration(MAX_CHUNK_S as f32 - 2.0);
    let segs = vad.segments_from_samples(vp, pcm).map_err(|e| anyhow!("VAD : {e:?}"))?;

    let sr = SAMPLE_RATE as f64;
    let pad = (PAD_S * sr) as usize;
    let mut chunks: Vec<Chunk> = Vec::new();
    for i in 0..segs.num_segments() {
        let Some(s) = segs.get_segment(i) else { continue };
        // Les bornes VAD sont en centièmes de seconde.
        let a = ((s.start as f64 / 100.0) * sr) as usize;
        let b = (((s.end as f64 / 100.0) * sr) as usize).min(pcm.len());
        let a = a.saturating_sub(pad);
        let b = (b + pad).min(pcm.len());
        if b <= a {
            continue;
        }
        match chunks.last_mut() {
            Some(c) if (a as f64 - c.end as f64) / sr < MAX_GAP_S && (b - c.start) as f64 / sr < MAX_CHUNK_S => c.end = c.end.max(b),
            _ => chunks.push(Chunk { start: a, end: b }),
        }
    }
    Ok(chunks)
}

fn dtw_preset(m: WhisperModel) -> DtwModelPreset {
    match m {
        WhisperModel::Base => DtwModelPreset::Base,
        WhisperModel::Small => DtwModelPreset::Small,
        WhisperModel::Medium => DtwModelPreset::Medium,
        WhisperModel::LargeV3Turbo => DtwModelPreset::LargeV3Turbo,
    }
}

fn is_punct_only(bytes: &[u8]) -> bool {
    let s = String::from_utf8_lossy(bytes);
    let t = s.trim();
    !t.is_empty() && t.chars().all(|c| c.is_ascii_punctuation() || "«»…–—¿¡".contains(c))
}

/// Mot en construction : octets UTF-8 (un caractère accentué peut être coupé entre deux tokens).
struct RawWord {
    bytes: Vec<u8>,
    start: f64,
    end: f64,
}

/// Transcrit `pcm` (mono 16 kHz) et renvoie un projet (un seul locuteur « Voix 1 » pour l'instant).
/// `progress` renvoie `false` pour annuler.
pub fn transcribe(pcm: &[f32], opts: &TranscribeOptions, mut progress: impl FnMut(Progress) -> bool) -> Result<Project> {
    let model_path = models::ensure(opts.model.file_name(), &opts.model.url(), |done, total| {
        progress(Progress::Download { file: opts.model.file_name().into(), done, total });
    })?;
    let vad_path = models::ensure(models::VAD_FILE, models::VAD_URL, |done, total| {
        progress(Progress::Download { file: models::VAD_FILE.into(), done, total });
    })?;

    if !progress(Progress::Vad) {
        anyhow::bail!("annulé");
    }
    let chunks = speech_chunks(vad_path.to_str().unwrap(), pcm, opts.threads)?;

    let mut cp = WhisperContextParameters::default();
    cp.use_gpu(opts.use_gpu);
    cp.flash_attn(false); // incompatible avec DTW
    cp.dtw_parameters.mode = DtwMode::ModelPreset { model_preset: dtw_preset(opts.model) };
    let ctx = WhisperContext::new_with_params(model_path.to_str().unwrap(), cp).map_err(|e| anyhow!("chargement du modèle : {e:?}"))?;
    let mut state = ctx.create_state().map_err(|e| anyhow!("{e:?}"))?;
    let eot = ctx.token_eot();

    let mut project = Project { language: opts.language.clone().unwrap_or_default(), ..Default::default() };
    let speaker = project.add_speaker("Voix 1");
    let sr = SAMPLE_RATE as f64;

    for (ci, chunk) in chunks.iter().enumerate() {
        if !progress(Progress::Chunk { index: ci, count: chunks.len() }) {
            anyhow::bail!("annulé");
        }
        let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
        params.set_n_threads(opts.threads as i32);
        params.set_language(opts.language.as_deref());
        params.set_detect_language(opts.language.is_none());
        params.set_no_context(true);
        params.set_token_timestamps(true);
        params.set_suppress_nst(true);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);
        state.full(params, &pcm[chunk.start..chunk.end]).map_err(|e| anyhow!("whisper : {e:?}"))?;

        let base = opts.offset + chunk.start as f64 / sr;
        let chunk_end = opts.offset + chunk.end as f64 / sr;
        for seg in state.as_iter() {
            let mut words: Vec<RawWord> = Vec::new();
            for ti in 0..seg.n_tokens() {
                let Some(tok) = seg.get_token(ti) else { continue };
                let d = tok.token_data();
                if d.id >= eot {
                    continue; // tokens spéciaux et horodatages
                }
                let Ok(bytes) = tok.to_bytes() else { continue };
                if bytes.is_empty() {
                    continue;
                }
                // Temps en centièmes de seconde, relatif au bloc. DTW si disponible.
                let t_start = if d.t_dtw >= 0 { d.t_dtw } else { d.t0 };
                let start = base + t_start as f64 / 100.0;
                let end = base + d.t1.max(d.t0) as f64 / 100.0;
                let new_word = bytes[0] == b' ' && !is_punct_only(bytes);
                match words.last_mut() {
                    Some(w) if !new_word => {
                        w.bytes.extend_from_slice(bytes);
                        w.end = w.end.max(end);
                    }
                    _ => words.push(RawWord { bytes: bytes.to_vec(), start, end: end.max(start) }),
                }
            }

            // Bornes cohérentes : fin ≤ début du mot suivant, durée minimale.
            let mut out: Vec<Word> = Vec::with_capacity(words.len());
            for i in 0..words.len() {
                let text = String::from_utf8_lossy(&words[i].bytes).trim().to_string();
                if text.is_empty() {
                    continue;
                }
                let start = words[i].start.clamp(base, chunk_end);
                let next = words.get(i + 1).map(|n| n.start).unwrap_or(chunk_end);
                // Les fins de tokens Whisper sont peu fiables : on estime la durée d'après le
                // nombre de lettres (~13 lettres/s), bornée par le début du mot suivant.
                // L'alignement forcé (étape suivante) affine ensuite ces bornes.
                let letters = text.chars().filter(|c| c.is_alphanumeric()).count() as f64;
                let estimate = start + 0.05 + letters * 0.075;
                let limit = next.min(chunk_end).max(start + 0.02);
                let end = words[i].end.max(estimate).min(limit);
                out.push(Word { text, start, end });
            }

            // Coupe la réplique sur les silences > 1 s.
            let mut cur: Vec<Word> = Vec::new();
            for w in out {
                if cur.last().is_some_and(|p| w.start - p.end > 1.0) {
                    project.lines.push(Line { speaker, words: std::mem::take(&mut cur) });
                }
                cur.push(w);
            }
            if !cur.is_empty() {
                project.lines.push(Line { speaker, words: cur });
            }
        }
    }
    project.normalize();
    Ok(project)
}
