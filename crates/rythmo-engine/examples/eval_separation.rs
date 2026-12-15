//! Mesure l'isolation des voix : SI-SDR (dB) du mélange et de la voix isolée par rapport à la voix seule.
//! Usage : eval_separation <voix_seule> <mélange>
use rythmo_engine::stages::{separate::Separator, VoiceIsolator};
use rythmo_engine::{audio, AudioSource, Task};
use std::path::Path;

fn si_sdr(reference: &[f32], estimate: &[f32]) -> f64 {
    let n = reference.len().min(estimate.len());
    let (r, e) = (&reference[..n], &estimate[..n]);
    let dot: f64 = r.iter().zip(e).map(|(a, b)| *a as f64 * *b as f64).sum();
    let rr: f64 = r.iter().map(|a| (*a as f64).powi(2)).sum();
    let alpha = dot / rr.max(1e-12);
    let target: f64 = r.iter().map(|a| (alpha * *a as f64).powi(2)).sum();
    let noise: f64 = r.iter().zip(e).map(|(a, b)| (*b as f64 - alpha * *a as f64).powi(2)).sum();
    10.0 * (target / noise.max(1e-12)).log10()
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let clean = audio::extract_pcm(Path::new(&args[1]), 0, 0.0, None)?;
    let mix = audio::extract_pcm(Path::new(&args[2]), 0, 0.0, None)?;
    let t0 = std::time::Instant::now();
    let mut task = Task::silent();
    let mut sep = Separator::load(8, false, &mut task)?;
    let total = mix.len() as f64 / 16000.0;
    let iso = sep.isolate(&AudioSource::new(&args[2], 0), &mut task)?;
    println!("durées : voix {:.2} s, mélange {:.2} s, isolée {:.2} s", clean.len() as f64 / 16e3, total, iso.len() as f64 / 16e3);
    println!("SI-SDR mélange  : {:6.2} dB", si_sdr(&clean, &mix));
    println!("SI-SDR isolée   : {:6.2} dB", si_sdr(&clean, &iso));
    println!("temps : {:.1} s pour {:.0} s d'audio", t0.elapsed().as_secs_f32(), total);
    Ok(())
}
