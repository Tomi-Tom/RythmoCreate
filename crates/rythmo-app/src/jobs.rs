//! Tâches de fond (analyse, export, forme d'onde) avec progression et annulation.

use rythmo_core::Project;
use rythmo_engine::media::ffmpeg_bin;
use rythmo_engine::{analyze, export, AnalyzeOptions, ExportOptions};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Default)]
pub struct JobStatus {
    pub label: String,
    pub fraction: Option<f32>,
    pub done: bool,
    pub error: Option<String>,
    pub result: Option<Project>,
}

pub struct Job {
    pub title: String,
    pub status: Arc<Mutex<JobStatus>>,
    cancel: Arc<AtomicBool>,
    pub started: Instant,
}

impl Job {
    fn spawn(title: &str, work: impl FnOnce(&dyn Fn(String, Option<f32>) -> bool) -> anyhow::Result<Option<Project>> + Send + 'static) -> Job {
        let status = Arc::new(Mutex::new(JobStatus { label: "Démarrage…".into(), ..Default::default() }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (st, cc) = (status.clone(), cancel.clone());
        std::thread::spawn(move || {
            let report = |label: String, fraction: Option<f32>| {
                let mut s = st.lock().unwrap();
                s.label = label;
                s.fraction = fraction;
                !cc.load(Ordering::Relaxed)
            };
            let res = work(&report);
            let mut s = st.lock().unwrap();
            s.done = true;
            match res {
                Ok(p) => s.result = p,
                Err(e) => s.error = Some(format!("{e:#}")),
            }
        });
        Job { title: title.into(), status, cancel, started: Instant::now() }
    }

    pub fn analyze(opts: AnalyzeOptions) -> Job {
        Job::spawn("Analyse", move |report| {
            let p = analyze(&opts, |stage| report(stage.label(), stage.fraction()))?;
            Ok(Some(p))
        })
    }

    pub fn export(project: Project, opts: ExportOptions) -> Job {
        Job::spawn("Export", move |report| {
            export(&project, &opts, |done, total| {
                report(format!("Images {done} / {total}"), Some(done as f32 / total.max(1) as f32))
            })?;
            Ok(None)
        })
    }

    /// Réidentifie les locuteurs d'un projet existant (audio du film entier).
    pub fn speakers(mut project: Project, media: PathBuf, track: usize, num: Option<usize>) -> Job {
        Job::spawn("Identification des locuteurs", move |report| {
            report("Extraction de l'audio…".into(), None);
            let pcm = rythmo_engine::audio::extract_pcm(&media, track, 0.0, None)?;
            let threads = std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4);
            let mut model = rythmo_engine::speakers::SpeakerModel::load(threads, |d, t| {
                report("Téléchargement du modèle de voix…".into(), Some(d as f32 / t.max(1) as f32));
            })?;
            rythmo_engine::speakers::diarize(&mut project, &mut model, &pcm, 0.0, num, |i, n| {
                report(format!("Identification des locuteurs ({:.0} %)", i as f32 * 100.0 / n.max(1) as f32), Some(i as f32 / n.max(1) as f32))
            })?;
            Ok(Some(project))
        })
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Forme d'onde : amplitude max par tranche de 10 ms (0-255), calculée en arrière-plan.
pub const PEAKS_PER_SEC: f64 = 100.0;

pub fn spawn_waveform(path: PathBuf, track: usize) -> Arc<Mutex<Vec<u8>>> {
    let peaks = Arc::new(Mutex::new(Vec::new()));
    let out = peaks.clone();
    std::thread::spawn(move || {
        let Ok(mut child) = Command::new(ffmpeg_bin())
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(&path)
            .args(["-map", &format!("0:a:{track}"), "-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        let Some(stdout) = child.stdout.take() else { return };
        let mut reader = std::io::BufReader::with_capacity(1 << 16, stdout);
        let per_bin = (8000.0 / PEAKS_PER_SEC) as usize * 2; // octets par tranche de 10 ms
        let mut bin = vec![0u8; per_bin];
        let mut local = Vec::new();
        while reader.read_exact(&mut bin).is_ok() {
            let m = bin.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap_or(0);
            local.push(((m as f32 / 32768.0).sqrt() * 255.0) as u8);
            if local.len() >= 3000 {
                out.lock().unwrap().append(&mut local);
            }
        }
        out.lock().unwrap().append(&mut local);
        let _ = child.wait();
    });
    peaks
}
