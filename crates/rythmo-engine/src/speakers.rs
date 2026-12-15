//! Identification des locuteurs (« diarisation ») : empreinte vocale par réplique
//! (WeSpeaker ResNet34, ONNX) puis regroupement hiérarchique par similarité cosinus.

use crate::audio::SAMPLE_RATE;
use crate::models;
use anyhow::{anyhow, bail, Result};
use ort::session::Session;
use ort::value::Tensor;
use rustfft::{num_complex::Complex32, FftPlanner};
use rythmo_core::{Project, Speaker, PALETTE};

pub const MODEL_FILE: &str = "wespeaker-voxceleb-resnet34-lm.onnx";
pub const MODEL_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx";

const N_MELS: usize = 80;
const FRAME: usize = 400; // 25 ms
const SHIFT: usize = 160; // 10 ms
const NFFT: usize = 512;
/// En dessous, l'empreinte est peu fiable : la réplique est rattachée au locuteur le plus proche.
const MIN_RELIABLE_S: f64 = 0.8;
/// Au-delà, on ne garde que le centre de la réplique.
const MAX_SEGMENT_S: f64 = 10.0;
/// Seuil de similarité (moyenne) en dessous duquel deux groupes sont des voix différentes.
pub const DEFAULT_THRESHOLD: f32 = 0.42;

/// Banc de filtres mel au format Kaldi (80 bandes, 20 Hz – 8 kHz).
struct MelBank {
    /// Pour chaque bande : premier indice FFT et poids.
    bins: Vec<(usize, Vec<f32>)>,
    window: Vec<f32>,
}

impl MelBank {
    fn new() -> MelBank {
        let mel = |f: f32| 1127.0 * (1.0 + f / 700.0).ln();
        let (low, high) = (mel(20.0), mel(SAMPLE_RATE as f32 / 2.0));
        let delta = (high - low) / (N_MELS as f32 + 1.0);
        let n_bins = NFFT / 2;
        let bins = (0..N_MELS)
            .map(|b| {
                let (left, center, right) = (low + b as f32 * delta, low + (b + 1) as f32 * delta, low + (b + 2) as f32 * delta);
                let mut first = None;
                let mut w = Vec::new();
                for i in 0..n_bins {
                    let m = mel(i as f32 * SAMPLE_RATE as f32 / NFFT as f32);
                    if m > left && m < right {
                        first.get_or_insert(i);
                        w.push(if m <= center { (m - left) / (center - left) } else { (right - m) / (right - center) });
                    }
                }
                (first.unwrap_or(0), w)
            })
            .collect();
        // Fenêtre de Povey (Hann^0.85).
        let window = (0..FRAME).map(|i| (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (FRAME - 1) as f32).cos()).powf(0.85)).collect();
        MelBank { bins, window }
    }

    /// Caractéristiques fbank [trames × 80], moyenne retirée (global-mean).
    fn fbank(&self, pcm: &[f32], fft: &dyn rustfft::Fft<f32>) -> Vec<f32> {
        if pcm.len() < FRAME {
            return Vec::new();
        }
        let n_frames = 1 + (pcm.len() - FRAME) / SHIFT;
        let mut out = vec![0f32; n_frames * N_MELS];
        let mut frame = vec![0f32; FRAME];
        let mut buf = vec![Complex32::new(0.0, 0.0); NFFT];
        for f in 0..n_frames {
            let s = &pcm[f * SHIFT..f * SHIFT + FRAME];
            // Échelle int16 (normalize_samples = 0), retrait de la composante continue.
            let mean = s.iter().sum::<f32>() / FRAME as f32 * 32768.0;
            for (d, x) in frame.iter_mut().zip(s) {
                *d = x * 32768.0 - mean;
            }
            // Préaccentuation 0.97 (Kaldi : de la fin vers le début).
            for i in (1..FRAME).rev() {
                frame[i] -= 0.97 * frame[i - 1];
            }
            frame[0] -= 0.97 * frame[0];
            for (i, c) in buf.iter_mut().enumerate() {
                *c = Complex32::new(if i < FRAME { frame[i] * self.window[i] } else { 0.0 }, 0.0);
            }
            fft.process(&mut buf);
            let row = &mut out[f * N_MELS..(f + 1) * N_MELS];
            for (b, (first, w)) in self.bins.iter().enumerate() {
                let e: f32 = w.iter().enumerate().map(|(k, wk)| wk * buf[first + k].norm_sqr()).sum();
                row[b] = e.max(f32::EPSILON).ln();
            }
        }
        // Normalisation par moyenne globale.
        for b in 0..N_MELS {
            let m = (0..n_frames).map(|f| out[f * N_MELS + b]).sum::<f32>() / n_frames as f32;
            for f in 0..n_frames {
                out[f * N_MELS + b] -= m;
            }
        }
        out
    }
}

pub struct SpeakerModel {
    session: Session,
    mel: MelBank,
    fft: std::sync::Arc<dyn rustfft::Fft<f32>>,
}

impl SpeakerModel {
    pub fn load(threads: usize, mut progress: impl FnMut(u64, u64)) -> Result<SpeakerModel> {
        let path = models::ensure(MODEL_FILE, MODEL_URL, |d, t| progress(d, t))?;
        let env = models::ort_env()?;
        let session = Session::builder(env)
            .map_err(|e| anyhow!("{e}"))?
            .with_intra_threads(threads)
            .map_err(|e| anyhow!("{e}"))?
            .commit_from_file(&path)
            .map_err(|e| anyhow!("chargement {} : {e}", path.display()))?;
        Ok(SpeakerModel { session, mel: MelBank::new(), fft: FftPlanner::new().plan_fft_forward(NFFT) })
    }

    /// Empreinte vocale normalisée (norme 1) d'un extrait mono 16 kHz.
    pub fn embed(&mut self, pcm: &[f32]) -> Result<Vec<f32>> {
        let feats = self.mel.fbank(pcm, self.fft.as_ref());
        let frames = feats.len() / N_MELS;
        if frames < 10 {
            bail!("extrait trop court");
        }
        let tensor = Tensor::from_array(([1usize, frames, N_MELS], feats)).map_err(|e| anyhow!("{e}"))?;
        let outputs = self.session.run(ort::inputs![tensor]).map_err(|e| anyhow!("inférence : {e}"))?;
        let (_, data) = outputs[0].try_extract_tensor::<f32>().map_err(|e| anyhow!("{e}"))?;
        let norm = data.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
        Ok(data.iter().map(|x| x / norm).collect())
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Regroupement hiérarchique (lien moyen) sur des vecteurs normalisés.
/// Renvoie l'étiquette de groupe de chaque vecteur, groupes numérotés par première apparition.
pub fn cluster(embs: &[Vec<f32>], weights: &[f32], num: Option<usize>, threshold: f32) -> Vec<usize> {
    let n = embs.len();
    if n == 0 {
        return Vec::new();
    }
    let mut sim = vec![0f32; n * n];
    for i in 0..n {
        for j in i + 1..n {
            let s = dot(&embs[i], &embs[j]);
            sim[i * n + j] = s;
            sim[j * n + i] = s;
        }
    }
    let mut size: Vec<f32> = weights.to_vec();
    let mut alive: Vec<bool> = vec![true; n];
    let mut label: Vec<usize> = (0..n).collect();
    let mut count = n;
    let target = num.unwrap_or(1).max(1);
    while count > target {
        let mut best = (f32::NEG_INFINITY, 0, 0);
        for i in 0..n {
            if !alive[i] {
                continue;
            }
            let row = &sim[i * n..(i + 1) * n];
            for j in i + 1..n {
                if alive[j] && row[j] > best.0 {
                    best = (row[j], i, j);
                }
            }
        }
        let (s, i, j) = best;
        if num.is_none() && s < threshold {
            break;
        }
        // Lance-Williams (lien moyen pondéré par la durée de parole).
        let (wi, wj) = (size[i], size[j]);
        for k in 0..n {
            if alive[k] && k != i && k != j {
                let v = (wi * sim[i * n + k] + wj * sim[j * n + k]) / (wi + wj);
                sim[i * n + k] = v;
                sim[k * n + i] = v;
            }
        }
        size[i] += wj;
        alive[j] = false;
        for l in label.iter_mut() {
            if *l == j {
                *l = i;
            }
        }
        count -= 1;
    }
    // Renumérotation par ordre d'apparition.
    let mut map = std::collections::HashMap::new();
    label.iter().map(|l| { let k = map.len(); *map.entry(*l).or_insert(k) }).collect()
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DiarizeStats {
    pub speakers: usize,
    pub lines: usize,
}

/// Attribue un locuteur à chaque réplique du projet. `pcm` commence à `offset` s dans le film.
/// `num` impose le nombre de locuteurs ; sinon il est estimé.
pub fn diarize(project: &mut Project, model: &mut SpeakerModel, pcm: &[f32], offset: f64, num: Option<usize>, mut progress: impl FnMut(usize, usize) -> bool) -> Result<DiarizeStats> {
    let sr = SAMPLE_RATE as f64;
    let n = project.lines.len();
    let mut embs: Vec<Option<Vec<f32>>> = vec![None; n];
    let mut durations = vec![0f32; n];
    for (i, line) in project.lines.iter().enumerate() {
        if !progress(i, n) {
            bail!("annulé");
        }
        let (mut a, mut b) = (line.start() - offset, line.end() - offset);
        durations[i] = (b - a).max(0.0) as f32;
        if b - a > MAX_SEGMENT_S {
            let mid = (a + b) / 2.0;
            a = mid - MAX_SEGMENT_S / 2.0;
            b = mid + MAX_SEGMENT_S / 2.0;
        }
        let (ia, ib) = (((a.max(0.0)) * sr) as usize, ((b * sr) as usize).min(pcm.len()));
        if ib <= ia {
            continue;
        }
        embs[i] = model.embed(&pcm[ia..ib]).ok();
    }
    progress(n, n);

    // Regroupement sur les répliques fiables.
    let reliable: Vec<usize> = (0..n).filter(|&i| embs[i].is_some() && durations[i] as f64 >= MIN_RELIABLE_S).collect();
    if reliable.is_empty() {
        bail!("pas assez de parole pour identifier les voix");
    }
    let vecs: Vec<Vec<f32>> = reliable.iter().map(|&i| embs[i].clone().unwrap()).collect();
    let w: Vec<f32> = reliable.iter().map(|&i| durations[i]).collect();
    let labels = cluster(&vecs, &w, num.map(|k| k.min(vecs.len())), DEFAULT_THRESHOLD);
    let k = labels.iter().max().map_or(1, |m| m + 1);

    // Centroïdes, puis rattachement des répliques courtes au plus proche.
    let mut centroids = vec![vec![0f32; vecs[0].len()]; k];
    for (v, &l) in vecs.iter().zip(&labels) {
        for (c, x) in centroids[l].iter_mut().zip(v) {
            *c += x;
        }
    }
    for c in &mut centroids {
        let norm = c.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
        c.iter_mut().for_each(|x| *x /= norm);
    }
    let mut assign = vec![0usize; n];
    for (r, &i) in reliable.iter().enumerate() {
        assign[i] = labels[r];
    }
    for i in 0..n {
        if reliable.binary_search(&i).is_ok() {
            continue;
        }
        assign[i] = match &embs[i] {
            Some(e) => (0..k).max_by(|&a, &b| dot(e, &centroids[a]).total_cmp(&dot(e, &centroids[b]))).unwrap_or(0),
            // Pas d'empreinte : même locuteur que la réplique précédente.
            None => if i > 0 { assign[i - 1] } else { 0 },
        };
    }

    // Locuteurs du projet : on garde les noms existants dans l'ordre, on complète.
    let lanes = project.style.lanes.max(1);
    let old: Vec<Speaker> = project.speakers.clone();
    project.speakers = (0..k)
        .map(|s| Speaker {
            id: s as u32,
            name: old.get(s).map(|o| o.name.clone()).filter(|nm| !nm.starts_with("Voix ") && !nm.starts_with("Locuteur ")).unwrap_or_else(|| format!("Locuteur {}", s + 1)),
            color: old.get(s).map(|o| o.color).unwrap_or(PALETTE[s % PALETTE.len()]),
            lane: s as u32 % lanes,
        })
        .collect();
    for (line, a) in project.lines.iter_mut().zip(&assign) {
        line.speaker = *a as u32;
    }
    Ok(DiarizeStats { speakers: k, lines: n })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_two_groups() {
        let a = vec![1.0, 0.0, 0.0];
        let a2 = vec![0.95, 0.31, 0.0];
        let b = vec![0.0, 0.0, 1.0];
        let b2 = vec![0.0, 0.3, 0.95];
        let l = cluster(&[a, b.clone(), a2, b2], &[1.0; 4], None, 0.5);
        assert_eq!(l, vec![0, 1, 0, 1]);
        let l = cluster(&[vec![1.0, 0.0], vec![0.0, 1.0]], &[1.0; 2], Some(1), 0.5);
        assert_eq!(l, vec![0, 0]);
    }

    #[test]
    fn fbank_shape_and_mean() {
        let mel = MelBank::new();
        let fft = FftPlanner::new().plan_fft_forward(NFFT);
        let pcm: Vec<f32> = (0..16000).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let f = mel.fbank(&pcm, fft.as_ref());
        assert_eq!(f.len() / N_MELS, 1 + (16000 - FRAME) / SHIFT);
        let m: f32 = (0..f.len() / N_MELS).map(|t| f[t * N_MELS + 10]).sum::<f32>();
        assert!(m.abs() < 1e-2);
    }
}
