//! Alignement forcé CTC : recale chaque mot (début ET fin) sur l'audio avec un modèle
//! wav2vec2 à caractères (ONNX). Précision typique : ~20-50 ms par mot.
//!
//! Pour chaque réplique : fenêtre audio → probabilités par trame (20 ms) et par caractère
//! → Viterbi CTC contraint au texte → trames occupées par chaque mot.

use crate::audio::SAMPLE_RATE;
use crate::models;
use anyhow::{anyhow, bail, Result};
use ort::session::Session;
use ort::value::Tensor;
use rythmo_core::Project;
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

/// Modèle d'alignement pour une langue.
pub struct AlignModelSpec {
    pub file: &'static str,
    pub url: &'static str,
    pub vocab_file: &'static str,
    pub vocab_url: &'static str,
}

pub fn model_for(lang: &str) -> Option<AlignModelSpec> {
    match lang {
        // jonatasgrosman/wav2vec2-large-xlsr-53-french (Apache-2.0), export ONNX int8.
        "fr" => Some(AlignModelSpec {
            file: "wav2vec2-fr-xlsr53-int8.onnx",
            url: "https://huggingface.co/XDcobra/wav2vec2-large-xlsr-53-french-ONNX/resolve/3c0b587393628693a0188aef25d29d6212dc8130/onnx/model_int8.onnx",
            vocab_file: "wav2vec2-fr-xlsr53-vocab.json",
            vocab_url: "https://huggingface.co/XDcobra/wav2vec2-large-xlsr-53-french-ONNX/resolve/3c0b587393628693a0188aef25d29d6212dc8130/vocab.json",
        }),
        // facebook/wav2vec2-base-960h (Apache-2.0), export ONNX int8.
        "en" => Some(AlignModelSpec {
            file: "wav2vec2-en-base960h-int8.onnx",
            url: "https://huggingface.co/onnx-community/wav2vec2-base-960h-ONNX/resolve/729c1a6730fb549c20a1c73a3d3f96f11020225e/onnx/model_quantized.onnx",
            vocab_file: "wav2vec2-en-base960h-vocab.json",
            vocab_url: "https://huggingface.co/onnx-community/wav2vec2-base-960h-ONNX/resolve/729c1a6730fb549c20a1c73a3d3f96f11020225e/vocab.json",
        }),
        _ => None,
    }
}

pub struct Aligner {
    session: Session,
    _env: ort::environment::Environment,
    vocab: HashMap<char, usize>,
    blank: usize,
    word_sep: Option<usize>,
    uppercase: bool,
}

/// Marge audio autour de chaque réplique (s).
const MARGIN: f64 = 0.3;

impl Aligner {
    pub fn load(lang: &str, threads: usize, use_gpu: bool, mut progress: impl FnMut(&str, u64, u64)) -> Result<Aligner> {
        let spec = model_for(lang).ok_or_else(|| anyhow!("pas de modèle d'alignement pour la langue « {lang} »"))?;
        let vocab_path = models::ensure(spec.vocab_file, spec.vocab_url, |d, t| progress(spec.vocab_file, d, t))?;
        let model_path = models::ensure(spec.file, spec.url, |d, t| progress(spec.file, d, t))?;

        let raw: HashMap<String, usize> = serde_json::from_str(&std::fs::read_to_string(vocab_path)?)?;
        let mut vocab = HashMap::new();
        for (k, v) in &raw {
            let mut chars = k.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                vocab.insert(c, *v);
            }
        }
        let blank = *raw.get("<pad>").unwrap_or(&0);
        let word_sep = raw.get("|").copied();
        let uppercase = vocab.contains_key(&'A') && !vocab.contains_key(&'a');

        let env = ort::init().with_name("rythmo").build().map_err(|e| anyhow!("onnxruntime : {e}"))?;
        let mut builder = Session::builder(&env).map_err(|e| anyhow!("{e}"))?.with_intra_threads(threads).map_err(|e| anyhow!("{e}"))?;
        if use_gpu {
            #[cfg(feature = "cuda")]
            {
                builder = builder.with_execution_providers([ort::ep::CUDA::default().build()]).map_err(|e| anyhow!("{e}"))?;
            }
        }
        let session = builder.commit_from_file(&model_path).map_err(|e| anyhow!("chargement {} : {e}", model_path.display()))?;
        Ok(Aligner { session, _env: env, vocab, blank, word_sep, uppercase })
    }

    /// Convertit un mot en indices de caractères du vocabulaire (accents retirés si inconnus).
    fn tokens(&self, word: &str) -> Vec<usize> {
        let mut out = Vec::new();
        for c in word.chars() {
            let c = if self.uppercase { c.to_uppercase().next().unwrap_or(c) } else { c.to_lowercase().next().unwrap_or(c) };
            let c = match c {
                '’' | 'ʼ' | '`' => '\'',
                other => other,
            };
            if let Some(&id) = self.vocab.get(&c) {
                out.push(id);
            } else if c == 'œ' || c == 'Œ' {
                out.extend(['o', 'e'].iter().filter_map(|x| self.vocab.get(x)));
            } else {
                // é → e, etc.
                for d in c.to_string().nfd() {
                    if let Some(&id) = self.vocab.get(&d) {
                        out.push(id);
                    }
                }
            }
        }
        out
    }

    /// Log-probabilités [trames × vocab] pour une fenêtre audio.
    fn emissions(&mut self, pcm: &[f32]) -> Result<(Vec<f32>, usize, usize)> {
        // Normalisation moyenne nulle / variance unité (do_normalize).
        let n = pcm.len().max(1) as f32;
        let mean = pcm.iter().sum::<f32>() / n;
        let var = pcm.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / n;
        let inv = 1.0 / (var + 1e-7).sqrt();
        let input: Vec<f32> = pcm.iter().map(|x| (x - mean) * inv).collect();
        let tensor = Tensor::from_array(([1usize, input.len()], input)).map_err(|e| anyhow!("{e}"))?;
        let outputs = self.session.run(ort::inputs![tensor]).map_err(|e| anyhow!("inférence : {e}"))?;
        let (shape, data) = outputs[0].try_extract_tensor::<f32>().map_err(|e| anyhow!("{e}"))?;
        if shape.len() != 3 {
            bail!("sortie inattendue {shape:?}");
        }
        let (frames, v) = (shape[1] as usize, shape[2] as usize);
        let mut logp = data.to_vec();
        for row in logp.chunks_mut(v) {
            let m = row.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
            let lse = m + row.iter().map(|x| (x - m).exp()).sum::<f32>().ln();
            for x in row.iter_mut() {
                *x -= lse;
            }
        }
        Ok((logp, frames, v))
    }

    /// Recale tous les mots du projet. `pcm` commence à `offset` secondes dans le film.
    pub fn align_project(&mut self, project: &mut Project, pcm: &[f32], offset: f64, mut progress: impl FnMut(usize, usize) -> bool) -> Result<AlignStats> {
        let sr = SAMPLE_RATE as f64;
        let audio_end = offset + pcm.len() as f64 / sr;
        let mut stats = AlignStats::default();
        let count = project.lines.len();
        for li in 0..count {
            if !progress(li, count) {
                bail!("annulé");
            }
            let (start, end) = (project.lines[li].start(), project.lines[li].end());
            // Fenêtre : marge, sans empiéter sur les répliques voisines.
            let prev_end = if li > 0 { project.lines[li - 1].end() } else { f64::NEG_INFINITY };
            let next_start = project.lines.get(li + 1).map_or(f64::INFINITY, |l| l.start());
            let w0 = (start - MARGIN).max(prev_end.min(start)).max(offset);
            let w1 = (end + MARGIN).min(next_start.max(end)).min(audio_end);
            if w1 - w0 < 0.1 {
                stats.skipped += 1;
                continue;
            }
            let a = ((w0 - offset) * sr) as usize;
            let b = (((w1 - offset) * sr) as usize).min(pcm.len());
            let (logp, frames, v) = self.emissions(&pcm[a..b])?;
            let frame_dur = (w1 - w0) / frames as f64;

            // Séquence de cibles + correspondance cible → mot.
            let words = &project.lines[li].words;
            let mut targets: Vec<usize> = Vec::new();
            let mut owner: Vec<Option<usize>> = Vec::new();
            for (wi, w) in words.iter().enumerate() {
                let toks = self.tokens(&w.text);
                if toks.is_empty() {
                    continue;
                }
                if let (Some(sep), false) = (self.word_sep, targets.is_empty()) {
                    targets.push(sep);
                    owner.push(None);
                }
                for t in toks {
                    targets.push(t);
                    owner.push(Some(wi));
                }
            }
            if targets.is_empty() {
                stats.skipped += 1;
                continue;
            }
            let Some(path) = ctc_viterbi(&logp, frames, v, &targets, self.blank) else {
                stats.skipped += 1;
                continue;
            };
            // Trames de chaque mot.
            let mut span: Vec<Option<(usize, usize)>> = vec![None; words.len()];
            for (f, tgt) in path.iter().enumerate() {
                if let Some(Some(wi)) = tgt.map(|j| owner[j]) {
                    let s = span[wi].get_or_insert((f, f));
                    s.1 = f;
                }
            }
            let words = &mut project.lines[li].words;
            for (wi, s) in span.iter().enumerate() {
                if let Some((f0, f1)) = s {
                    words[wi].start = w0 + *f0 as f64 * frame_dur;
                    words[wi].end = w0 + (*f1 + 1) as f64 * frame_dur;
                    stats.aligned += 1;
                }
            }
            // Mots sans caractères alignables (nombres, symboles) : interpolés entre voisins.
            for wi in 0..words.len() {
                if span[wi].is_none() {
                    let prev = if wi > 0 { words[wi - 1].end } else { words[wi].start };
                    let next = words.get(wi + 1).map_or(words[wi].end, |n| n.start);
                    if next > prev {
                        words[wi].start = prev;
                        words[wi].end = next;
                    }
                }
            }
        }
        progress(count, count);
        project.normalize();
        Ok(stats)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct AlignStats {
    pub aligned: usize,
    pub skipped: usize,
}

/// Viterbi CTC : pour chaque trame, l'indice de la cible émise (ou `None` pour blanc).
/// `logp` est [frames × v]. Renvoie `None` si l'audio est trop court pour le texte.
pub fn ctc_viterbi(logp: &[f32], frames: usize, v: usize, targets: &[usize], blank: usize) -> Option<Vec<Option<usize>>> {
    let j = targets.len();
    let s_len = 2 * j + 1; // blanc, c0, blanc, c1, …, blanc
    let label = |s: usize| if s % 2 == 0 { blank } else { targets[s / 2] };
    // Trames minimales nécessaires (répétitions consécutives exigent un blanc).
    let repeats = targets.windows(2).filter(|w| w[0] == w[1]).count();
    if frames < j + repeats {
        return None;
    }
    const NEG: f32 = f32::NEG_INFINITY;
    let mut score = vec![NEG; s_len];
    let mut back = vec![0u8; frames * s_len]; // 0 : reste, 1 : depuis s-1, 2 : depuis s-2
    score[0] = logp[blank];
    score[1] = logp[label(1)];
    for t in 1..frames {
        let row = &logp[t * v..(t + 1) * v];
        let mut next = vec![NEG; s_len];
        for s in 0..s_len {
            let mut best = score[s];
            let mut from = 0u8;
            if s >= 1 && score[s - 1] > best {
                best = score[s - 1];
                from = 1;
            }
            if s >= 2 && s % 2 == 1 && label(s) != label(s - 2) && score[s - 2] > best {
                best = score[s - 2];
                from = 2;
            }
            if best > NEG {
                next[s] = best + row[label(s)];
                back[t * s_len + s] = from;
            }
        }
        score = next;
    }
    let mut s = if score[s_len - 1] >= score[s_len - 2] { s_len - 1 } else { s_len - 2 };
    if score[s] == NEG {
        return None;
    }
    let mut path = vec![None; frames];
    for t in (0..frames).rev() {
        path[t] = (s % 2 == 1).then_some(s / 2);
        if t > 0 {
            s -= back[t * s_len + s] as usize;
        }
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Émissions synthétiques : blanc, a, a, blanc, b, blanc → a sur trames 1-2, b sur trame 4.
    #[test]
    fn viterbi_simple() {
        let v = 3; // 0 = blanc, 1 = a, 2 = b
        let hot = |k: usize| -> Vec<f32> { (0..v).map(|i| if i == k { -0.01 } else { -5.0 }).collect() };
        let logp: Vec<f32> = [0, 1, 1, 0, 2, 0].iter().flat_map(|&k| hot(k)).collect();
        let path = ctc_viterbi(&logp, 6, v, &[1, 2], 0).unwrap();
        assert_eq!(path, vec![None, Some(0), Some(0), None, Some(1), None]);
    }

    #[test]
    fn viterbi_repeated_needs_blank() {
        let v = 2;
        let hot = |k: usize| -> Vec<f32> { (0..v).map(|i| if i == k { -0.01 } else { -5.0 }).collect() };
        let logp: Vec<f32> = [1, 0, 1].iter().flat_map(|&k| hot(k)).collect();
        let path = ctc_viterbi(&logp, 3, v, &[1, 1], 0).unwrap();
        assert_eq!(path, vec![Some(0), None, Some(1)]);
        assert!(ctc_viterbi(&logp[..2 * v], 2, v, &[1, 1], 0).is_none());
    }
}
