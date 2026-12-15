//! Export : rend les images de la bande et les envoie à ffmpeg.
//! Une seule passe produit la vidéo incrustée et/ou la bande seule (ProRes 4444 avec alpha).

use crate::media::{ffmpeg_bin, probe, SAFE_INPUT};
use crate::task::Task;
use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use rythmo_core::{Layout, Project};
use rythmo_render::{to_straight_rgba, Renderer};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoder {
    /// NVENC si disponible, sinon x264.
    #[default]
    Auto,
    Nvenc,
    X264,
}

#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub video: PathBuf,
    /// Vidéo avec bande incrustée (mp4).
    pub burned: Option<PathBuf>,
    /// Bande seule avec transparence (mov ProRes 4444).
    pub band_only: Option<PathBuf>,
    /// Début de l'extrait (s).
    pub start: f64,
    /// Durée de l'extrait (s) ; `None` = jusqu'à la fin.
    pub duration: Option<f64>,
    /// Piste audio à garder dans la vidéo incrustée.
    pub audio_track: usize,
    /// Fichier audio à utiliser à la place de la piste d'origine (ex. version sans voix),
    /// aligné sur le début de l'extrait.
    pub audio_override: Option<PathBuf>,
    /// Cadence de sortie (images/s) ; `None` = celle de la source. Une cadence élevée (60)
    /// rend le défilement de la bande plus fluide.
    pub fps: Option<f64>,
    pub encoder: Encoder,
}

fn nvenc_available() -> bool {
    static CACHE: OnceLock<bool> = OnceLock::new();
    *CACHE.get_or_init(|| {
        Command::new(ffmpeg_bin())
            .args(["-v", "error", "-f", "lavfi", "-i", "color=s=256x256:d=0.1", "-frames:v", "1", "-c:v", "h264_nvenc", "-f", "null", "-"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

fn video_codec_args(enc: Encoder) -> Vec<String> {
    let use_nvenc = match enc {
        Encoder::Nvenc => true,
        Encoder::X264 => false,
        Encoder::Auto => nvenc_available(),
    };
    let a: &[&str] = if use_nvenc {
        &["-c:v", "h264_nvenc", "-preset", "p5", "-cq", "20", "-pix_fmt", "yuv420p"]
    } else {
        &["-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p"]
    };
    a.iter().map(|s| s.to_string()).collect()
}

/// Exporte la vidéo incrustée et/ou la bande seule (progression et annulation via `task`).
pub fn export(project: &Project, opts: &ExportOptions, task: &mut Task) -> Result<()> {
    if opts.burned.is_none() && opts.band_only.is_none() {
        bail!("aucune sortie demandée");
    }
    let info = probe(&opts.video)?;
    if info.width == 0 {
        bail!("ce fichier ne contient pas d'image : l'export demande une vidéo");
    }
    let fps = opts.fps.filter(|f| *f > 1.0).unwrap_or(info.fps());
    let style = &project.style;
    let (bw, bh) = Renderer::band_size(style, info.width, info.height);
    let duration = opts.duration.unwrap_or(info.duration - opts.start).min(info.duration - opts.start);
    if duration <= 0.0 {
        bail!("extrait vide (début {} / durée média {})", opts.start, info.duration);
    }
    let total = (duration * fps).round() as u64;
    let rate = match opts.fps.filter(|f| *f > 1.0) {
        Some(f) => format!("{f}"),
        None => format!("{}/{}", info.fps_num, info.fps_den),
    };
    // Vidéo source amenée à la cadence de sortie si elle diffère.
    let video_in = if opts.fps.is_some() { format!("[0:v]fps={rate},setsar=1") } else { "[0:v]setsar=1".to_string() };

    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-y", "-v", "error", "-stats"]);
    let band_input;
    if opts.burned.is_some() {
        cmd.args(["-ss", &opts.start.to_string(), "-t", &duration.to_string()]).args(SAFE_INPUT).arg("-i").arg(&opts.video);
        band_input = 1;
    } else {
        band_input = 0;
    }
    cmd.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{bw}x{bh}"), "-r", &rate]).args(SAFE_INPUT).args(["-i", "pipe:0"]);
    // Piste audio de remplacement (entrée suivante).
    let audio_map = match (&opts.burned, &opts.audio_override) {
        (Some(_), Some(audio)) => {
            cmd.args(SAFE_INPUT).arg("-i").arg(audio);
            format!("{}:a:0", band_input + 1)
        }
        _ => format!("0:a:{}?", opts.audio_track),
    };

    let mut fc = Vec::new();
    let (burn_band, only_band) = match (&opts.burned, &opts.band_only) {
        (Some(_), Some(_)) => {
            fc.push(format!("[{band_input}:v]split=2[bb][bo]"));
            ("[bb]".to_string(), "[bo]".to_string())
        }
        _ => (format!("[{band_input}:v]"), format!("[{band_input}:v]")),
    };
    if opts.burned.is_some() {
        match style.layout {
            Layout::Below => fc.push(format!("{video_in},pad=iw:ih+{bh}:0:0:black[base];[base]{burn_band}overlay=0:main_h-overlay_h:format=auto[out]")),
            Layout::Overlay => fc.push(format!("{video_in}[base];[base]{burn_band}overlay=0:main_h-overlay_h:format=auto[out]")),
        }
    }
    if !fc.is_empty() {
        cmd.args(["-filter_complex", &fc.join(";")]);
    }
    if let Some(out) = &opts.burned {
        cmd.args(["-map", "[out]", "-map", &audio_map]);
        cmd.args(video_codec_args(opts.encoder));
        cmd.args(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]).arg(out);
    }
    if let Some(out) = &opts.band_only {
        cmd.args(["-map", &only_band]);
        cmd.args(["-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le"]).arg(out);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::inherit());

    let mut child = cmd.spawn().context("impossible de lancer ffmpeg")?;
    let mut stdin = child.stdin.take().context("stdin ffmpeg")?;
    let renderer = Renderer::new();
    let batch = (rayon::current_num_threads() * 2).max(4) as u64;

    let mut i = 0u64;
    let write_result: Result<()> = (|| {
        while i < total {
            let n = batch.min(total - i);
            let frames: Vec<Vec<u8>> = (i..i + n)
                .into_par_iter()
                .map(|f| {
                    let t = opts.start + f as f64 / fps;
                    let mut pm = Pixmap::new(bw, bh).expect("pixmap");
                    renderer.render(project, t, &mut pm);
                    let mut buf = Vec::new();
                    to_straight_rgba(&pm, &mut buf);
                    buf
                })
                .collect();
            for f in &frames {
                stdin.write_all(f).context("écriture vers ffmpeg")?;
            }
            i += n;
            task.step(format!("Export : image {i} / {total}"), Some(i as f32 / total.max(1) as f32))?;
        }
        Ok(())
    })();
    drop(stdin);
    let status = child.wait()?;
    write_result?;
    if !status.success() {
        bail!("ffmpeg a échoué ({status})");
    }
    Ok(())
}
