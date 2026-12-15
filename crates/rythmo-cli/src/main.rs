//! RythmoCreate en ligne de commande : analyse, édition par lots, sous-titres, export.

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use rythmo_core::formats::{srt::WriteOptions, SubtitleFormat};
use rythmo_core::{Line, Project, Word};
use rythmo_engine::media::sources;
use rythmo_engine::models::{WhisperModel, CATALOG};
use rythmo_engine::{analyze, export, identify_speakers, probe, realign, AnalyzeOptions, Encoder, ExportOptions, Task};
use rythmo_render::Renderer;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "rythmo", version, about = "RythmoCreate — bandes rythmo en ligne de commande")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

/// Options communes aux commandes qui calculent (GPU, piste audio).
#[derive(Args, Clone)]
struct Compute {
    /// Index de la piste audio (0 = première).
    #[arg(long, default_value_t = 0)]
    audio_track: usize,
    /// Désactive le GPU.
    #[arg(long)]
    cpu: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// Affiche les informations d'un média (pistes audio, durée, cadence).
    Info { media: PathBuf },
    /// Analyse un média (fichier ou adresse web) : transcription, calage, locuteurs, plans.
    #[command(alias = "transcribe")]
    Analyze {
        /// Fichier vidéo ou adresse (YouTube…, nécessite yt-dlp).
        input: String,
        #[arg(short, long, default_value = "projet.rythmo.json")]
        out: PathBuf,
        /// Langue (fr, en…) ou « auto ».
        #[arg(short, long, default_value = "fr")]
        lang: String,
        /// base | small | medium | large-v3-turbo
        #[arg(short, long, default_value = "large-v3-turbo")]
        model: String,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long)]
        duration: Option<f64>,
        /// Isoler les voix (retirer musique et bruitages) avant la transcription.
        #[arg(long)]
        isolate: bool,
        #[arg(long)]
        no_align: bool,
        #[arg(long)]
        no_speakers: bool,
        /// Nombre de locuteurs (sinon estimé).
        #[arg(long)]
        speakers: Option<usize>,
        #[arg(long)]
        no_cuts: bool,
        #[command(flatten)]
        compute: Compute,
    },
    /// Réidentifie les locuteurs d'un projet existant.
    Speakers {
        project: PathBuf,
        /// Nombre de locuteurs (sinon estimé).
        #[arg(short, long)]
        num: Option<usize>,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[command(flatten)]
        compute: Compute,
    },
    /// Recale chaque mot d'un projet sur l'audio (après corrections ou import de sous-titres).
    Realign {
        project: PathBuf,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[command(flatten)]
        compute: Compute,
    },
    /// Crée un projet à partir de sous-titres (.srt / .vtt), puis le recale sur l'audio.
    ImportSubs {
        subtitles: PathBuf,
        /// Vidéo correspondante.
        #[arg(short, long)]
        media: PathBuf,
        #[arg(short, long, default_value = "fr")]
        lang: String,
        #[arg(short, long, default_value = "projet.rythmo.json")]
        out: PathBuf,
        /// Ne pas recaler (garder le timing des sous-titres).
        #[arg(long)]
        no_align: bool,
        /// Identifier aussi les locuteurs.
        #[arg(long)]
        speakers: bool,
        #[command(flatten)]
        compute: Compute,
    },
    /// Exporte les dialogues en sous-titres (.srt / .vtt d'après l'extension).
    ExportSubs {
        project: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        /// Préfixer par le nom du locuteur.
        #[arg(long)]
        names: bool,
    },
    /// Produit une piste sans voix (musique + bruitages) et/ou les voix seules (FLAC).
    Stems {
        media: PathBuf,
        /// Sortie sans voix (.flac).
        #[arg(long)]
        without_voices: Option<PathBuf>,
        /// Sortie voix seules (.flac).
        #[arg(long)]
        voices: Option<PathBuf>,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long)]
        duration: Option<f64>,
        #[command(flatten)]
        compute: Compute,
    },
    /// Liste, télécharge ou supprime les modèles.
    Models {
        /// Télécharge un modèle (identifiant) ou « all ».
        #[arg(long)]
        download: Option<String>,
        /// Supprime un modèle (identifiant).
        #[arg(long)]
        delete: Option<String>,
    },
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
    /// Exporte la vidéo incrustée et/ou la bande seule.
    Export {
        project: PathBuf,
        /// Vidéo source (par défaut : celle du projet).
        #[arg(short, long)]
        video: Option<PathBuf>,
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
        /// Cadence de sortie (images/s) ; 0 = celle de la source.
        #[arg(long, default_value_t = 60.0)]
        fps: f64,
        /// Piste audio de remplacement (ex. sortie de `stems --without-voices`).
        #[arg(long)]
        audio: Option<PathBuf>,
    },
}

/// Tâche affichant la progression sur une seule ligne du terminal.
fn terminal_task() -> Task<'static> {
    let mut last = String::new();
    Task::new(move |p| {
        if p.label != last {
            let mut err = std::io::stderr();
            let _ = write!(err, "\r\x1b[2K{}", p.label);
            let _ = err.flush();
            last = p.label.clone();
        }
        true
    })
}

fn done(msg: impl std::fmt::Display) {
    eprintln!("\r\x1b[2K{msg}");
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

fn word_count(p: &Project) -> usize {
    p.lines.iter().map(|l| l.words.len()).sum()
}

fn main() -> Result<()> {
    let t0 = std::time::Instant::now();
    match Cli::parse().cmd {
        Cmd::Info { media } => {
            let i = probe(&media)?;
            println!("{} × {} · {:.3} i/s · {:.1} s", i.width, i.height, i.fps(), i.duration);
            for a in &i.audio {
                println!("piste audio {} : {} {} {}", a.index, a.codec, a.language.as_deref().unwrap_or("?"), a.title.as_deref().unwrap_or(""));
            }
        }
        Cmd::Analyze { input, out, lang, model, start, duration, isolate, no_align, no_speakers, speakers, no_cuts, compute } => {
            let mut task = terminal_task();
            let media = sources::resolve(&input, &mut task)?;
            let opts = AnalyzeOptions {
                media,
                audio_track: compute.audio_track,
                language: (lang != "auto").then_some(lang),
                model: WhisperModel::parse(&model)?,
                start,
                duration,
                use_gpu: !compute.cpu,
                isolate_voices: isolate,
                align: !no_align,
                speakers: !no_speakers,
                num_speakers: speakers,
                cuts: !no_cuts,
            };
            let p = analyze(&opts, &mut task)?;
            p.save(&out)?;
            done(format!("{} répliques, {} mots, {} locuteurs, {} plans en {:.1} s → {}", p.lines.len(), word_count(&p), p.speakers.len(), p.cuts.len(), t0.elapsed().as_secs_f32(), out.display()));
        }
        Cmd::Speakers { project, num, out, compute } => {
            let mut p = Project::load(&project)?;
            let n = identify_speakers(&mut p, compute.audio_track, num, !compute.cpu, &mut terminal_task())?;
            p.save(out.as_ref().unwrap_or(&project))?;
            done(format!("{n} locuteurs sur {} répliques en {:.1} s", p.lines.len(), t0.elapsed().as_secs_f32()));
        }
        Cmd::Realign { project, out, compute } => {
            let mut p = Project::load(&project)?;
            realign(&mut p, compute.audio_track, !compute.cpu, &mut terminal_task())?;
            p.save(out.as_ref().unwrap_or(&project))?;
            done(format!("{} mots recalés en {:.1} s", word_count(&p), t0.elapsed().as_secs_f32()));
        }
        Cmd::ImportSubs { subtitles, media, lang, out, no_align, speakers, compute } => {
            let format = SubtitleFormat::from_path(&subtitles).context("extension non reconnue (.srt ou .vtt)")?;
            let text = std::fs::read_to_string(&subtitles)?;
            let mut p = Project { media: media.to_string_lossy().into(), language: lang, ..Default::default() };
            p.add_speaker("Locuteur 1");
            p.lines = format.parse(&text)?;
            p.normalize();
            let mut task = terminal_task();
            if !no_align {
                realign(&mut p, compute.audio_track, !compute.cpu, &mut task)?;
            }
            if speakers {
                identify_speakers(&mut p, compute.audio_track, None, !compute.cpu, &mut task)?;
            }
            p.cuts = rythmo_engine::media::detect_cuts(&media, 0.0, None, 10.0)?;
            p.save(&out)?;
            done(format!("{} répliques importées, {} mots → {}", p.lines.len(), word_count(&p), out.display()));
        }
        Cmd::ExportSubs { project, out, names } => {
            let p = Project::load(&project)?;
            let format = SubtitleFormat::from_path(&out).context("extension de sortie non reconnue (.srt ou .vtt)")?;
            std::fs::write(&out, format.write(&p, &WriteOptions { speaker_names: names, ..Default::default() }))?;
            done(format!("{} → {}", format.name(), out.display()));
        }
        Cmd::Models { download, delete } => {
            if let Some(id) = delete {
                let m = CATALOG.iter().find(|m| m.id == id).with_context(|| format!("modèle inconnu « {id} »"))?;
                m.delete()?;
                done(format!("{} supprimé", m.name));
            }
            if let Some(id) = download {
                let mut task = terminal_task();
                for m in CATALOG.iter().filter(|m| id == "all" || m.id == id) {
                    m.ensure(&mut task)?;
                }
                done("Modèles prêts.");
            }
            for m in CATALOG {
                println!("{} {:<24} {:<38} {:>6} Mo  {:<11} {}", if m.is_downloaded() { "✓" } else { " " }, m.id, m.name, m.size / 1_000_000, m.license, m.purpose.label());
            }
            println!("Dossier : {}", rythmo_engine::models::models_dir().display());
        }
        Cmd::Demo { out } => {
            demo_project().save(&out)?;
            println!("Projet de démo écrit : {}", out.display());
        }
        Cmd::Frame { project, time, out, width, video_height } => {
            let p = Project::load(&project)?;
            let (w, h) = Renderer::band_size(&p.style, width, video_height);
            let mut pm = tiny_skia::Pixmap::new(w, h).context("taille invalide")?;
            Renderer::new().render(&p, time, &mut pm);
            pm.save_png(&out)?;
            println!("{}", out.display());
        }
        Cmd::Stems { media, without_voices, voices, start, duration, compute } => {
            use rythmo_engine::{write_stem, AudioSource, Stem};
            if without_voices.is_none() && voices.is_none() {
                bail!("indiquez --without-voices et/ou --voices");
            }
            let source = AudioSource::new(&media, compute.audio_track).range(start, duration);
            let mut task = terminal_task();
            for (stem, out) in [(Stem::WithoutVoices, without_voices), (Stem::VoicesOnly, voices)] {
                if let Some(out) = out {
                    write_stem(&source, stem, &out, !compute.cpu, &mut task)?;
                    done(format!("{} → {}", if stem == Stem::WithoutVoices { "Sans voix" } else { "Voix seules" }, out.display()));
                }
            }
        }
        Cmd::Export { project, video, burned, band, start, duration, speed, audio_track, encoder, fps, audio } => {
            let mut p = Project::load(&project)?;
            if let Some(s) = speed {
                p.style.pixels_per_second = s;
            }
            let video = video.unwrap_or_else(|| PathBuf::from(&p.media));
            if !Path::new(&video).exists() {
                bail!("vidéo introuvable : {}", video.display());
            }
            let encoder = match encoder.as_str() {
                "nvenc" => Encoder::Nvenc,
                "x264" => Encoder::X264,
                _ => Encoder::Auto,
            };
            let opts = ExportOptions { video, burned, band_only: band, start, duration, audio_track, audio_override: audio, fps: (fps > 0.0).then_some(fps), encoder };
            export(&p, &opts, &mut terminal_task())?;
            done(format!("Export terminé en {:.1} s", t0.elapsed().as_secs_f32()));
        }
    }
    Ok(())
}
