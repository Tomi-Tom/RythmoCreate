//! Isolation des voix (UVR MDX-Net « Voc_FT », ONNX) : retire musique et bruitages avant
//! la transcription. Traitement en flux : la mémoire reste constante quelle que soit la durée.

use super::VoiceIsolator;
use crate::media::audio::SAMPLE_RATE;
use crate::media::AudioSource;
use crate::models::{self, UVR_VOC_FT};
use crate::task::Task;
use anyhow::{anyhow, Context, Result};
use ort::session::Session;
use ort::value::Tensor;
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use std::io::Read;
use std::sync::Arc;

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
    pub fn load(threads: usize, use_gpu: bool, task: &mut Task) -> Result<Separator> {
        let session = models::onnx_session(&UVR_VOC_FT, threads, use_gpu, task)?;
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

impl VoiceIsolator for Separator {
    fn isolate(&mut self, source: &AudioSource, task: &mut Task) -> Result<Vec<f32>> {
        let mut resampler = Resampler::new();
        let mut out16 = Vec::new();
        self.stream(source, "Isolation des voix", task, |_, _, vl, vr, last| {
            let mono: Vec<f32> = vl.iter().zip(vr).map(|(a, b)| 0.5 * (a + b)).collect();
            resampler.push(&mono, &mut out16, last);
            Ok(())
        })?;
        Ok(out16)
    }
}

/// Piste à produire par [`Separator::write_stem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stem {
    /// Musique et bruitages (mélange d'origine moins les voix) : la piste « M&E » du doublage.
    WithoutVoices,
    /// Voix seules.
    VoicesOnly,
}

impl Separator {
    /// Écrit une piste stéréo 44,1 kHz (FLAC) sans voix, ou avec les voix seules.
    pub fn write_stem(&mut self, source: &AudioSource, stem: Stem, out: &std::path::Path, task: &mut Task) -> Result<()> {
        let mut enc = std::process::Command::new(crate::media::ffmpeg_bin())
            .args(["-v", "error", "-y", "-f", "f32le", "-ar", &SR.to_string(), "-ac", "2"])
            .args(crate::media::SAFE_INPUT)
            .args(["-i", "pipe:0", "-c:a", "flac"])
            .arg(out)
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .context("impossible de lancer ffmpeg (encodage)")?;
        let mut stdin = enc.stdin.take().context("entrée ffmpeg")?;
        let label = match stem {
            Stem::WithoutVoices => "Suppression des voix",
            Stem::VoicesOnly => "Extraction des voix",
        };
        let result = self.stream(source, label, task, |ml, mr, vl, vr, _| {
            let mut buf = Vec::with_capacity(ml.len() * 8);
            for i in 0..ml.len() {
                let (l, r) = match stem {
                    Stem::WithoutVoices => (ml[i] - vl[i], mr[i] - vr[i]),
                    Stem::VoicesOnly => (vl[i], vr[i]),
                };
                buf.extend_from_slice(&l.to_le_bytes());
                buf.extend_from_slice(&r.to_le_bytes());
            }
            use std::io::Write;
            stdin.write_all(&buf).context("écriture vers ffmpeg")
        });
        drop(stdin);
        let out_status = enc.wait_with_output()?;
        result?;
        if !out_status.status.success() {
            anyhow::bail!("encodage de la piste échoué : {}", String::from_utf8_lossy(&out_status.stderr));
        }
        Ok(())
    }

    /// Lit la source en stéréo 44,1 kHz par fenêtres et transmet, pour chaque portion utile,
    /// le mélange d'origine et les voix estimées : `sink(mix_g, mix_d, voix_g, voix_d, dernier)`.
    fn stream(&mut self, source: &AudioSource, label: &str, task: &mut Task, mut sink: impl FnMut(&[f32], &[f32], &[f32], &[f32], bool) -> Result<()>) -> Result<()> {
        let total_secs = source.seconds()?;
        let mut child = source.command(SR as u32, 2).stderr(std::process::Stdio::null()).spawn().context("impossible de lancer ffmpeg")?;
        let mut stdout = std::io::BufReader::with_capacity(1 << 20, child.stdout.take().context("stdout ffmpeg")?);
        let result = self.run(&mut stdout, total_secs, label, task, &mut sink);
        if result.is_err() {
            let _ = child.kill();
        }
        let _ = child.wait();
        result
    }

    /// Boucle de traitement en flux sur un PCM stéréo 44,1 kHz (f32le).
    fn run(&mut self, stdout: &mut impl Read, total_secs: f64, label: &str, task: &mut Task, sink: &mut impl FnMut(&[f32], &[f32], &[f32], &[f32], bool) -> Result<()>) -> Result<()> {
        // Tampons stéréo, précédés de TRIM zéros (comme l'implémentation de référence).
        let mut l: Vec<f32> = vec![0.0; TRIM];
        let mut r: Vec<f32> = vec![0.0; TRIM];
        let mut consumed = 0usize; // échantillons d'entrée réels lus
        let mut produced = 0usize; // échantillons de sortie (44,1 kHz) émis
        let mut eof = false;
        let mut bytes = vec![0u8; 8 * 16384];
        loop {
            // Remplit jusqu'à une fenêtre complète.
            while !eof && l.len() < CHUNK {
                let n = read_full(stdout, &mut bytes)?;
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
            let [vl, vr] = self.process_chunk(&l[..CHUNK], &r[..CHUNK])?;
            // Partie utile : [TRIM, TRIM+GEN), bornée par ce qui reste réellement à produire.
            let take = GEN.min(consumed - produced);
            let span = TRIM..TRIM + take;
            produced += take;
            let last = eof && produced >= consumed;
            sink(&l[span.clone()], &r[span.clone()], &vl[span.clone()], &vr[span], last)?;
            let done = produced as f64 / SR as f64;
            task.step(format!("{label} ({:.0} %)", done * 100.0 / total_secs.max(1e-6)), Some((done / total_secs.max(1e-6)) as f32))?;
            if last {
                break;
            }
            l.drain(..GEN.min(l.len()));
            r.drain(..GEN.min(r.len()));
            l.truncate(real.saturating_sub(GEN));
            r.truncate(real.saturating_sub(GEN));
        }
        Ok(())
    }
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
