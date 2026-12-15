use anyhow::Result;
use clap::{Parser, Subcommand};
use rythmo_core::{Line, Project, Word};
use rythmo_engine::{export, Encoder, ExportOptions};
use rythmo_render::Renderer;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "rythmo", version, about = "RythmoCreate — bandes rythmo en ligne de commande")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Crée un projet de démonstration.
    Demo {
        #[arg(short, long, default_value = "demo.rythmo.json")]
        out: PathBuf,
    },
    /// Rend une image PNG de la bande à l'instant donné.
    Frame {
        project: PathBuf,
        #[arg(short, long)]
        time: f64,
        #[arg(short, long, default_value = "frame.png")]
        out: PathBuf,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        video_height: u32,
    },
    /// Transcrit les dialogues d'un film et crée le projet (mots horodatés).
    Transcribe {
        media: PathBuf,
        #[arg(short, long, default_value = "projet.rythmo.json")]
        out: PathBuf,
        /// Langue (fr, en…) ou « auto ».
        #[arg(short, long, default_value = "fr")]
        lang: String,
        /// base | small | medium | large-v3-turbo
        #[arg(short, long, default_value = "large-v3-turbo")]
        model: String,
        #[arg(long, default_value_t = 0)]
        audio_track: usize,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long)]
        duration: Option<f64>,
        /// Désactive le GPU.
        #[arg(long)]
        cpu: bool,
        /// Ne pas affiner le timing par alignement forcé.
        #[arg(long)]
        no_align: bool,
        /// Ne pas détecter les changements de plan.
        #[arg(long)]
        no_cuts: bool,
    },
    /// Exporte la vidéo incrustée et/ou la bande seule.
    Export {
        project: PathBuf,
        /// Vidéo source.
        #[arg(short, long)]
        video: PathBuf,
        /// Sortie vidéo incrustée (.mp4).
        #[arg(long)]
        burned: Option<PathBuf>,
        /// Sortie bande seule avec alpha (.mov).
        #[arg(long)]
        band: Option<PathBuf>,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long)]
        duration: Option<f64>,
        /// Vitesse de défilement (px/s à 1920 px), remplace celle du projet.
        #[arg(long)]
        speed: Option<f32>,
        #[arg(long, default_value_t = 0)]
        audio_track: usize,
        /// auto | nvenc | x264
        #[arg(long, default_value = "auto")]
        encoder: String,
    },
}

fn demo_project() -> Project {
    let mut p = Project { language: "fr".into(), ..Default::default() };
    let a = p.add_speaker("Alice");
    let b = p.add_speaker("Bob");
    let mk = |sp, ws: &[(&str, f64, f64)]| Line {
        speaker: sp,
        words: ws.iter().map(|&(t, s, e)| Word { text: t.into(), start: s, end: e }).collect(),
    };
    p.lines = vec![
        mk(a, &[("Salut", 2.0, 2.45), ("Bob,", 2.5, 2.9), ("tu", 3.1, 3.25), ("viens", 3.3, 3.7), ("ce", 3.75, 3.9), ("soir", 3.95, 4.6), ("?", 4.6, 4.7)]),
        mk(b, &[("Nooooon", 4.9, 6.2), ("!", 6.2, 6.3), ("Je", 6.6, 6.75), ("peux", 6.8, 7.1), ("pas.", 7.15, 7.6)]),
        mk(a, &[("Pourquoi", 7.4, 7.9), ("?", 7.9, 8.0)]),
        mk(b, &[("J'ai", 8.6, 8.85), ("piscine.", 8.9, 9.6)]),
    ];
    p.cuts = vec![4.8, 8.3];
    p
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Demo { out } => {
            demo_project().save(&out)?;
            println!("Projet de démo écrit : {}", out.display());
        }
        Cmd::Frame { project, time, out, width, video_height } => {
            let p = Project::load(&project)?;
            let (w, h) = Renderer::band_size(&p.style, width, video_height);
            let mut pm = tiny_skia::Pixmap::new(w, h).expect("taille");
            Renderer::new().render(&p, time, &mut pm);
            pm.save_png(&out)?;
            println!("{}", out.display());
        }
        Cmd::Transcribe { media, out, lang, model, audio_track, start, duration, cpu, no_align, no_cuts } => {
            use rythmo_engine::{analyze, models::WhisperModel, AnalyzeOptions};
            let t0 = std::time::Instant::now();
            let opts = AnalyzeOptions {
                media,
                audio_track,
                language: (lang != "auto").then_some(lang),
                model: WhisperModel::parse(&model)?,
                start,
                duration,
                use_gpu: !cpu,
                align: !no_align,
                cuts: !no_cuts,
            };
            let mut last = String::new();
            let p = analyze(&opts, |stage| {
                let label = stage.label();
                // N'affiche que les changements (évite d'inonder le terminal).
                let key: String = label.chars().filter(|c| !c.is_ascii_digit()).collect();
                if key != last || stage.fraction().is_some() {
                    eprint!("\r\x1b[2K{label}");
                    if key != last && stage.fraction().is_none() {
                        eprintln!();
                    }
                    last = key;
                }
                true
            })?;
            p.save(&out)?;
            let words: usize = p.lines.iter().map(|l| l.words.len()).sum();
            eprintln!("\n{} répliques, {words} mots, {} plans en {:.1}s → {}", p.lines.len(), p.cuts.len(), t0.elapsed().as_secs_f32(), out.display());
        }
        Cmd::Export { project, video, burned, band, start, duration, speed, audio_track, encoder } => {
            let mut p = Project::load(&project)?;
            if let Some(s) = speed {
                p.style.pixels_per_second = s;
            }
            let encoder = match encoder.as_str() {
                "nvenc" => Encoder::Nvenc,
                "x264" => Encoder::X264,
                _ => Encoder::Auto,
            };
            let opts = ExportOptions { video, burned, band_only: band, start, duration, audio_track, encoder };
            let t0 = std::time::Instant::now();
            export(&p, &opts, |done, total| {
                if done == total || done % 240 < 32 {
                    eprint!("\rimages {done}/{total}");
                }
                true
            })?;
            eprintln!("\nTerminé en {:.1}s", t0.elapsed().as_secs_f32());
        }
    }
    Ok(())
}
