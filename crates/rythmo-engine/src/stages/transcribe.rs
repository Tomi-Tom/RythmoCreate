//! Transcription Whisper locale (whisper.cpp) avec horodatage mot par mot.
//!
//! 1. VAD Silero → zones de parole (pas de transcription des silences = pas d'hallucinations)
//! 2. Regroupement des zones en blocs ≤ ~28 s
//! 3. Whisper sur chaque bloc, horodatage des tokens par DTW → mots

use super::Transcriber;
use crate::media::audio::SAMPLE_RATE;
use crate::models::{WhisperModel, SILERO_VAD};
use crate::task::Task;
use anyhow::{anyhow, Result};
use rythmo_core::{Line, Word};
use std::path::PathBuf;
use whisper_rs::{
    DtwMode, DtwModelPreset, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters,
    WhisperVadContext, WhisperVadContextParams, WhisperVadParams,
};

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

/// Transcripteur Whisper (modèle chargé une fois, réutilisable sur plusieurs extraits).
pub struct WhisperTranscriber {
    ctx: WhisperContext,
    vad_path: PathBuf,
    language: Option<String>,
    detected: Option<String>,
    threads: usize,
}

impl WhisperTranscriber {
    /// `language` : code (« fr », « en »…) ou `None` pour la détection automatique.
    pub fn load(model: WhisperModel, language: Option<String>, threads: usize, use_gpu: bool, task: &mut Task) -> Result<Self> {
        let model_path = model.spec().ensure(task)?;
        let vad_path = SILERO_VAD.ensure(task)?;
        task.step("Chargement du modèle de transcription…", None)?;
        let mut cp = WhisperContextParameters::default();
        cp.use_gpu(use_gpu);
        cp.flash_attn(false); // incompatible avec DTW
        cp.dtw_parameters.mode = DtwMode::ModelPreset { model_preset: dtw_preset(model) };
        let ctx = WhisperContext::new_with_params(model_path.to_str().unwrap(), cp).map_err(|e| anyhow!("chargement du modèle : {e:?}"))?;
        Ok(WhisperTranscriber { ctx, vad_path, language, detected: None, threads })
    }

    /// Langue utilisée : imposée, ou détectée lors de la dernière transcription.
    pub fn language(&self) -> Option<String> {
        self.language.clone().or_else(|| self.detected.clone())
    }
}

impl Transcriber for WhisperTranscriber {
    fn transcribe(&mut self, pcm: &[f32], offset: f64, task: &mut Task) -> Result<Vec<Line>> {
        task.step("Détection de la parole…", None)?;
        let chunks = speech_chunks(self.vad_path.to_str().unwrap(), pcm, self.threads)?;
        let mut state = self.ctx.create_state().map_err(|e| anyhow!("{e:?}"))?;
        let eot = self.ctx.token_eot();
        let sr = SAMPLE_RATE as f64;
        let speaker = 0;
        let mut lines: Vec<Line> = Vec::new();

        for (ci, chunk) in chunks.iter().enumerate() {
            task.count("Transcription", ci, chunks.len())?;
            let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
            params.set_n_threads(self.threads as i32);
            params.set_language(self.language.as_deref());
            params.set_detect_language(false);
            params.set_no_context(true);
            params.set_token_timestamps(true);
            params.set_suppress_nst(true);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_special(false);
            params.set_print_timestamps(false);
            state.full(params, &pcm[chunk.start..chunk.end]).map_err(|e| anyhow!("whisper : {e:?}"))?;
            if self.language.is_none() && self.detected.is_none() {
                self.detected = whisper_rs::get_lang_str(state.full_lang_id_from_state()).map(|s| s.to_string());
            }

            let base = offset + chunk.start as f64 / sr;
            let chunk_end = offset + chunk.end as f64 / sr;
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
                        lines.push(Line { speaker, words: std::mem::take(&mut cur) });
                    }
                    cur.push(w);
                }
                if !cur.is_empty() {
                    lines.push(Line { speaker, words: cur });
                }
            }
        }
        task.count("Transcription", chunks.len(), chunks.len())?;
        lines.sort_by(|a, b| a.start().total_cmp(&b.start()));
        Ok(lines)
    }
}
