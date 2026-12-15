//! Isolation des voix (UVR MDX-Net « Voc_FT », ONNX) : retire musique et bruitages avant
//! la transcription. Traitement en flux : la mémoire reste constante quelle que soit la durée.

use crate::audio::SAMPLE_RATE;
use crate::media::ffmpeg_bin;
use crate::models;
use anyhow::{anyhow, bail, Context, Result};
use ort::session::Session;
use ort::value::Tensor;
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

pub const MODEL_FILE: &str = "uvr-mdx-net-voc-ft.onnx";
pub const MODEL_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/source-separation-models/UVR-MDX-NET-Voc_FT.onnx";

const SR: usize = 44_100;
const N_FFT: usize = 6144;
const HOP: usize = 1024;
const DIM_F: usize = 3072;
const DIM_T: usize = 256;
/// Échantillons par fenêtre traitée par le modèle.
const CHUNK: usize = HOP * (DIM_T - 1);
/// Marge éliminée de chaque côté (artefacts de bord).
const TRIM: usize = N_FFT / 2;
/// Échantillons utiles produits par fenêtre.
const GEN: usize = CHUNK - 2 * TRIM;

pub struct Separator {
    session: Session,
    window: Vec<f32>,
    fwd: Arc<dyn Fft<f32>>,
    inv: Arc<dyn Fft<f32>>,
}

impl Separator {
    pub fn load(threads: usize, use_gpu: bool, mut progress: impl FnMut(u64, u64)) -> Result<Separator> {
        let path = models::ensure(MODEL_FILE, MODEL_URL, |d, t| progress(d, t))?;
        let env = models::ort_env()?;
        let mut builder = Session::builder(env).map_err(|e| anyhow!("{e}"))?.with_intra_threads(threads).map_err(|e| anyhow!("{e}"))?;
        if use_gpu {
            #[cfg(feature = "cuda")]
            {
                builder = builder.with_execution_providers([ort::ep::CUDA::default().build()]).map_err(|e| anyhow!("{e}"))?;
            }
        }
        let _ = use_gpu;
        let session = builder.commit_from_file(&path).map_err(|e| anyhow!("chargement {} : {e}", path.display()))?;
        // Fenêtre de Hann périodique (torch.hann_window).
        let window = (0..N_FFT).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N_FFT as f32).cos()).collect();
        let mut planner = FftPlanner::new();
        Ok(Separator { session, window, fwd: planner.plan_fft_forward(N_FFT), inv: planner.plan_fft_inverse(N_FFT) })
    }

    /// Voix d'une fenêtre stéréo (`CHUNK` échantillons par canal).
    fn process_chunk(&mut self, left: &[f32], right: &[f32]) -> Result<[Vec<f32>; 2]> {
        let tr = SepTransforms { window: &self.window, fwd: self.fwd.as_ref(), inv: self.inv.as_ref() };
        let specs = [tr.stft(left), tr.stft(right)];
        // Entrée [1, 4, DIM_F, DIM_T] : (réel G, imag G, réel D, imag D).
        let mut input = vec![0f32; 4 * DIM_F * DIM_T];
        for (c, spec) in specs.iter().enumerate() {
            for (t, frame) in spec.iter().enumerate() {
                for f in 0..DIM_F {
                    input[((2 * c) * DIM_F + f) * DIM_T + t] = frame[f].re;
                    input[((2 * c + 1) * DIM_F + f) * DIM_T + t] = frame[f].im;
                }
            }
        }
        let tensor = Tensor::from_array(([1usize, 4, DIM_F, DIM_T], input)).map_err(|e| anyhow!("{e}"))?;
        let outputs = self.session.run(ort::inputs![tensor]).map_err(|e| anyhow!("inférence : {e}"))?;
        let data = outputs[0].try_extract_tensor::<f32>().map_err(|e| anyhow!("{e}"))?.1.to_vec();
        drop(outputs);
        let mut res: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
        for (c, r) in res.iter_mut().enumerate() {
            let spec: Vec<Vec<Complex32>> = (0..DIM_T)
                .map(|t| {
                    (0..=N_FFT / 2)
                        .map(|f| if f < DIM_F { Complex32::new(data[((2 * c) * DIM_F + f) * DIM_T + t], data[((2 * c + 1) * DIM_F + f) * DIM_T + t]) } else { Complex32::new(0.0, 0.0) })
                        .collect()
                })
                .collect();
            *r = SepTransforms { window: &self.window, fwd: self.fwd.as_ref(), inv: self.inv.as_ref() }.istft(&spec);
        }
        Ok(res)
    }
}

/// Transformées de Fourier courtes (STFT / iSTFT) au format de torch (centrées, Hann).
struct SepTransforms<'a> {
    window: &'a [f32],
    fwd: &'a dyn Fft<f32>,
    inv: &'a dyn Fft<f32>,
}

impl SepTransforms<'_> {
    /// STFT centrée (réflexion) d'un canal de `CHUNK` échantillons → [DIM_T trames][N_FFT/2+1].
    pub(crate) fn stft(&self, x: &[f32]) -> Vec<Vec<Complex32>> {
        let pad = N_FFT / 2;
        let n = x.len();
        let at = |i: isize| -> f32 {
            // Indice dans le signal réfléchi aux deux bords.
            let mut j = i - pad as isize;
            if j < 0 {
                j = -j;
            }
            if j >= n as isize {
                j = 2 * (n as isize - 1) - j;
            }
            x[j.clamp(0, n as isize - 1) as usize]
        };
        (0..DIM_T)
            .map(|t| {
                let mut buf: Vec<Complex32> = (0..N_FFT).map(|k| Complex32::new(at((t * HOP + k) as isize) * self.window[k], 0.0)).collect();
                self.fwd.process(&mut buf);
                buf.truncate(N_FFT / 2 + 1);
                buf
            })
            .collect()
    }

    /// iSTFT centrée → `CHUNK` échantillons.
    pub(crate) fn istft(&self, spec: &[Vec<Complex32>]) -> Vec<f32> {
        let total = N_FFT + HOP * (DIM_T - 1);
        let mut out = vec![0f32; total];
        let mut norm = vec![0f32; total];
        let mut buf = vec![Complex32::new(0.0, 0.0); N_FFT];
        for (t, frame) in spec.iter().enumerate() {
            // Reconstitue le spectre complet (symétrie hermitienne).
            for k in 0..N_FFT {
                buf[k] = if k <= N_FFT / 2 { frame[k] } else { frame[N_FFT - k].conj() };
            }
            self.inv.process(&mut buf);
            for k in 0..N_FFT {
                let w = self.window[k];
                out[t * HOP + k] += buf[k].re / N_FFT as f32 * w;
                norm[t * HOP + k] += w * w;
            }
        }
        let pad = N_FFT / 2;
        (0..CHUNK).map(|i| out[i + pad] / norm[i + pad].max(1e-8)).collect()
    }

}

/// Rééchantillonneur 44,1 kHz → 16 kHz en flux (sinc fenêtré), avec réduction en mono.
struct Resampler {
    buf: Vec<f32>,
    /// Indice absolu (44,1 kHz) de `buf[0]`.
    base: usize,
    next_out: usize,
    kernel_half: usize,
}

impl Resampler {
    fn new() -> Resampler {
        Resampler { buf: Vec::new(), base: 0, next_out: 0, kernel_half: 32 }
    }

    fn push(&mut self, mono: &[f32], out: &mut Vec<f32>, flush: bool) {
        self.buf.extend_from_slice(mono);
        let ratio = SR as f64 / SAMPLE_RATE as f64;
        // Coupure à 7,2 kHz (sous Nyquist 8 kHz) en unités d'échantillons d'entrée.
        let fc = 7200.0 / SR as f64;
        let h = self.kernel_half as isize;
        loop {
            let pos = self.next_out as f64 * ratio;
            let center = pos.floor() as isize;
            let last_needed = center + h;
            let available = (self.base + self.buf.len()) as isize;
            if last_needed >= available && !flush {
                break;
            }
            if center >= available {
                break;
            }
            let mut acc = 0.0f64;
            let mut wsum = 0.0f64;
            for k in (center - h + 1)..=(center + h) {
                let d = pos - k as f64;
                let x = 2.0 * fc * d;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
                let win = 0.5 + 0.5 * (std::f64::consts::PI * d / h as f64).cos();
                let w = 2.0 * fc * sinc * win;
                let idx = k - self.base as isize;
                if idx >= 0 && (idx as usize) < self.buf.len() {
                    acc += w * self.buf[idx as usize] as f64;
                }
                wsum += w;
            }
            out.push((acc / wsum.max(1e-9)) as f32);
            self.next_out += 1;
        }
        // Libère ce qui n'est plus nécessaire.
        let keep_from = ((self.next_out as f64 * ratio).floor() as isize - h - 1).max(self.base as isize) as usize;
        let drop = keep_from - self.base;
        if drop > 0 {
            self.buf.drain(..drop.min(self.buf.len()));
            self.base += drop;
        }
    }
}

/// Extrait la piste `track` sur `[start, start+duration]`, isole les voix et renvoie du mono 16 kHz.
/// `progress(secondes_traitées, total)` renvoie `false` pour annuler.
pub fn isolate_voices(sep: &mut Separator, media: &Path, track: usize, start: f64, duration: Option<f64>, total_secs: f64, mut progress: impl FnMut(f64, f64) -> bool) -> Result<Vec<f32>> {
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-v", "error", "-nostdin"]);
    if start > 0.0 {
        cmd.args(["-ss", &start.to_string()]);
    }
    if let Some(d) = duration {
        cmd.args(["-t", &d.to_string()]);
    }
    cmd.arg("-i").arg(media).args(["-map", &format!("0:a:{track}"), "-ac", "2", "-ar", &SR.to_string(), "-f", "f32le", "pipe:1"]);
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().context("impossible de lancer ffmpeg")?;
    let mut stdout = std::io::BufReader::with_capacity(1 << 20, child.stdout.take().context("stdout ffmpeg")?);

    // Tampons stéréo, précédés de TRIM zéros (comme l'implémentation de référence).
    let mut l: Vec<f32> = vec![0.0; TRIM];
    let mut r: Vec<f32> = vec![0.0; TRIM];
    let mut resampler = Resampler::new();
    let mut out16 = Vec::new();
    let mut consumed = 0usize; // échantillons d'entrée réels lus
    let mut produced = 0usize; // échantillons de sortie (44,1 kHz) émis
    let mut eof = false;
    let mut bytes = vec![0u8; 8 * 16384];
    loop {
        // Remplit jusqu'à une fenêtre complète.
        while !eof && l.len() < CHUNK {
            let n = read_full(&mut stdout, &mut bytes)?;
            if n == 0 {
                eof = true;
                break;
            }
            for fr in bytes[..n - n % 8].chunks_exact(8) {
                l.push(f32::from_le_bytes([fr[0], fr[1], fr[2], fr[3]]));
                r.push(f32::from_le_bytes([fr[4], fr[5], fr[6], fr[7]]));
                consumed += 1;
            }
        }
        if l.len() <= TRIM || produced >= consumed {
            break;
        }
        let real = l.len();
        l.resize(CHUNK.max(real), 0.0);
        r.resize(CHUNK.max(real), 0.0);
        let [vl, vr] = sep.process_chunk(&l[..CHUNK], &r[..CHUNK])?;
        // Partie utile : [TRIM, TRIM+GEN), bornée par ce qui reste réellement à produire.
        let take = GEN.min(consumed - produced);
        let mono: Vec<f32> = (0..take).map(|i| 0.5 * (vl[TRIM + i] + vr[TRIM + i])).collect();
        produced += take;
        let last = eof && produced >= consumed;
        resampler.push(&mono, &mut out16, last);
        if !progress(produced as f64 / SR as f64, total_secs) {
            let _ = child.kill();
            bail!("annulé");
        }
        if last {
            break;
        }
        l.drain(..GEN.min(l.len()));
        r.drain(..GEN.min(r.len()));
        l.truncate(real.saturating_sub(GEN));
        r.truncate(real.saturating_sub(GEN));
    }
    let _ = child.wait();
    Ok(out16)
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stft_roundtrip() {
        let window: Vec<f32> = (0..N_FFT).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N_FFT as f32).cos()).collect();
        let mut planner = FftPlanner::new();
        // Séparateur factice sans modèle : seules les transformées sont testées.
        struct T {
            window: Vec<f32>,
            fwd: Arc<dyn Fft<f32>>,
            inv: Arc<dyn Fft<f32>>,
        }
        let t = T { window, fwd: planner.plan_fft_forward(N_FFT), inv: planner.plan_fft_inverse(N_FFT) };
        let x: Vec<f32> = (0..CHUNK).map(|i| ((i as f32 * 0.013).sin() + 0.3 * (i as f32 * 0.21).cos()) * 0.5).collect();
        // Copie locale des méthodes (mêmes formules que `Separator`).
        let sep = SepTransforms { window: &t.window, fwd: t.fwd.as_ref(), inv: t.inv.as_ref() };
        let y = sep.istft(&sep.stft(&x));
        let err = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-3, "erreur {err}");
    }

    #[test]
    fn resampler_keeps_low_tone_and_length() {
        let n = SR * 2;
        let x: Vec<f32> = (0..n).map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / SR as f32).sin()).collect();
        let mut rs = Resampler::new();
        let mut out = Vec::new();
        for c in x.chunks(10_000) {
            rs.push(c, &mut out, false);
        }
        rs.push(&[], &mut out, true);
        assert!((out.len() as i64 - 32_000).abs() <= 2, "{}", out.len());
        // Compare au sinus attendu à 16 kHz (hors bords).
        let err: f32 = (100..31_900).map(|i| (out[i] - (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 16_000.0).sin()).abs()).fold(0.0, f32::max);
        assert!(err < 0.02, "erreur {err}");
    }
}
