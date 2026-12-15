//! Lecteur : vidéo décodée par ffmpeg (thread), audio via rodio, horloge pilotée par l'audio.

use rythmo_engine::media::{ffmpeg_bin, probe, MediaInfo, SAFE_INPUT};
use std::io::Read;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Largeur maximale de la vidéo décodée pour l'aperçu.
const PREVIEW_MAX_W: u32 = 1280;
const AUDIO_RATE: u32 = 48_000;
const AUDIO_CHANNELS: u16 = 2;

pub struct Frame {
    pub t: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Flux de décodage vidéo à partir d'un instant donné.
struct VideoStream {
    rx: Receiver<Frame>,
    child: Child,
}

impl VideoStream {
    fn spawn(path: &Path, start: f64, w: u32, h: u32, fps: f64) -> Option<VideoStream> {
        let mut child = Command::new(ffmpeg_bin())
            .args(["-v", "error", "-nostdin", "-ss", &format!("{start:.3}")])
            .args(SAFE_INPUT)
            .arg("-i")
            .arg(path)
            .args(["-an", "-sn", "-vf", &format!("scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut out = child.stdout.take()?;
        let (tx, rx) = sync_channel::<Frame>(4);
        std::thread::spawn(move || {
            let size = (w * h * 4) as usize;
            let mut n = 0u64;
            loop {
                let mut buf = vec![0u8; size];
                if out.read_exact(&mut buf).is_err() {
                    break;
                }
                let frame = Frame { t: start + n as f64 / fps, width: w, height: h, rgba: buf };
                if tx.send(frame).is_err() {
                    break;
                }
                n += 1;
            }
        });
        Some(VideoStream { rx, child })
    }
}

impl Drop for VideoStream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Source audio rodio alimentée par un ffmpeg en arrière-plan.
struct StreamSource {
    rx: Receiver<Vec<f32>>,
    buf: Vec<f32>,
    pos: usize,
    done: bool,
}

impl Iterator for StreamSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.done {
            return None;
        }
        if self.pos >= self.buf.len() {
            match self.rx.try_recv() {
                Ok(b) => {
                    self.buf = b;
                    self.pos = 0;
                }
                Err(TryRecvError::Empty) => return Some(0.0), // données pas encore prêtes : silence
                Err(TryRecvError::Disconnected) => {
                    self.done = true;
                    return None;
                }
            }
            if self.buf.is_empty() {
                return Some(0.0);
            }
        }
        let s = self.buf[self.pos];
        self.pos += 1;
        Some(s)
    }
}

impl rodio::Source for StreamSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        NonZero::new(AUDIO_CHANNELS).unwrap()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        NonZero::new(AUDIO_RATE).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

struct AudioStream {
    player: rodio::Player,
    child: Child,
}

impl Drop for AudioStream {
    fn drop(&mut self) {
        self.player.stop();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_audio(mixer: &rodio::mixer::Mixer, path: &Path, track: usize, start: f64, volume: f32) -> Option<AudioStream> {
    let mut child = Command::new(ffmpeg_bin())
        .args(["-v", "error", "-nostdin", "-ss", &format!("{start:.3}")])
            .args(SAFE_INPUT)
            .arg("-i")
        .arg(path)
        .args(["-map", &format!("0:a:{track}"), "-ac", &AUDIO_CHANNELS.to_string(), "-ar", &AUDIO_RATE.to_string(), "-f", "f32le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = sync_channel::<Vec<f32>>(32);
    std::thread::spawn(move || {
        let mut bytes = vec![0u8; 4096 * 4];
        loop {
            if out.read_exact(&mut bytes).is_err() {
                break;
            }
            let samples = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            if tx.send(samples).is_err() {
                break;
            }
        }
    });
    // Laisse ffmpeg remplir un peu le tampon pour éviter un « trou » au démarrage.
    std::thread::sleep(Duration::from_millis(60));
    let player = rodio::Player::connect_new(mixer);
    player.set_volume(volume);
    player.append(StreamSource { rx, buf: Vec::new(), pos: 0, done: false });
    Some(AudioStream { player, child })
}

pub struct Player {
    pub path: Option<PathBuf>,
    pub info: Option<MediaInfo>,
    pub audio_track: usize,
    pub volume: f32,
    sink: Option<rodio::MixerDeviceSink>,
    playing: bool,
    /// Position quand en pause, ou position de départ de la lecture.
    base: f64,
    started: Instant,
    video: Option<VideoStream>,
    audio: Option<AudioStream>,
    /// Décodage d'une seule image (pause / déplacement).
    still: Option<VideoStream>,
    pub frame: Option<Frame>,
    pending: Option<Frame>,
    pub frame_dirty: bool,
    /// Fin de lecture automatique (aperçu d'un extrait).
    pub stop_at: Option<f64>,
}

impl Default for Player {
    fn default() -> Self {
        let sink = rodio::DeviceSinkBuilder::open_default_sink().ok().map(|mut s| {
            s.log_on_drop(false);
            s
        });
        Player {
            path: None,
            info: None,
            audio_track: 0,
            volume: 1.0,
            sink,
            playing: false,
            base: 0.0,
            started: Instant::now(),
            video: None,
            audio: None,
            still: None,
            frame: None,
            pending: None,
            frame_dirty: false,
            stop_at: None,
        }
    }
}

impl Player {
    pub fn open(&mut self, path: &Path) -> anyhow::Result<()> {
        let info = probe(path)?;
        if info.width == 0 {
            anyhow::bail!("ce fichier ne contient pas d'image (audio seul)");
        }
        self.pause();
        self.path = Some(path.to_path_buf());
        self.audio_track = 0;
        self.info = Some(info);
        self.base = 0.0;
        self.frame = None;
        self.request_still();
        Ok(())
    }

    pub fn has_audio_output(&self) -> bool {
        self.sink.is_some()
    }

    pub fn duration(&self) -> f64 {
        self.info.as_ref().map_or(0.0, |i| i.duration)
    }

    fn preview_size(&self) -> (u32, u32) {
        let info = self.info.as_ref().unwrap();
        let w = info.width.min(PREVIEW_MAX_W).max(2);
        let h = ((info.height as f64 * w as f64 / info.width.max(1) as f64).round() as u32).max(2);
        (w - w % 2, h - h % 2)
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Position courante (s).
    pub fn time(&self) -> f64 {
        if !self.playing {
            return self.base;
        }
        let elapsed = match &self.audio {
            Some(a) => a.player.get_pos().as_secs_f64(),
            None => self.started.elapsed().as_secs_f64(),
        };
        (self.base + elapsed).min(self.duration())
    }

    pub fn play(&mut self) {
        let (Some(path), Some(info)) = (self.path.clone(), self.info.clone()) else { return };
        if self.playing {
            return;
        }
        if self.base >= info.duration - 0.05 {
            self.base = 0.0;
        }
        let (w, h) = self.preview_size();
        self.still = None;
        self.video = VideoStream::spawn(&path, self.base, w, h, info.fps());
        self.audio = match (&self.sink, info.audio.is_empty()) {
            (Some(sink), false) => spawn_audio(sink.mixer(), &path, self.audio_track.min(info.audio.len() - 1), self.base, self.volume),
            _ => None,
        };
        self.started = Instant::now();
        self.playing = true;
    }

    pub fn pause(&mut self) {
        if self.playing {
            self.base = self.time();
            self.playing = false;
            self.video = None;
            self.audio = None;
            self.pending = None;
        }
    }

    pub fn toggle(&mut self) {
        if self.playing {
            self.pause()
        } else {
            self.play()
        }
    }

    pub fn seek(&mut self, t: f64) {
        let t = t.clamp(0.0, self.duration().max(0.0));
        let was_playing = self.playing;
        self.pause();
        self.base = t;
        if was_playing {
            self.play();
        } else {
            self.request_still();
        }
    }

    /// Lit l'intervalle [a, b] puis s'arrête.
    pub fn play_range(&mut self, a: f64, b: f64) {
        self.seek(a);
        self.stop_at = Some(b);
        self.play();
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v;
        if let Some(a) = &self.audio {
            a.player.set_volume(v);
        }
    }

    fn request_still(&mut self) {
        let (Some(path), Some(info)) = (self.path.clone(), self.info.clone()) else { return };
        let (w, h) = self.preview_size();
        self.still = VideoStream::spawn(&path, self.base, w, h, info.fps());
    }

    /// À appeler à chaque image d'interface : récupère l'image vidéo à afficher.
    pub fn update(&mut self) {
        if let Some(s) = &self.still {
            if let Ok(f) = s.rx.try_recv() {
                self.frame = Some(f);
                self.frame_dirty = true;
                self.still = None;
            }
        }
        if self.playing {
            let now = self.time();
            if let Some(stop) = self.stop_at {
                if now >= stop {
                    self.stop_at = None;
                    self.pause();
                    return;
                }
            }
            if now >= self.duration() - 0.02 {
                self.pause();
                return;
            }
            if let Some(v) = &self.video {
                // Affiche la dernière image dont l'instant est passé ; garde la suivante en attente.
                loop {
                    if self.pending.is_none() {
                        match v.rx.try_recv() {
                            Ok(f) => self.pending = Some(f),
                            Err(_) => break,
                        }
                    }
                    if self.pending.as_ref().is_some_and(|f| f.t <= now) {
                        self.frame = self.pending.take();
                        self.frame_dirty = true;
                    } else {
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nécessite `samples/feydeau.mp4` (ignoré sinon).
    #[test]
    fn plays_and_seeks() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/feydeau.mp4");
        if !path.exists() {
            eprintln!("échantillon absent, test ignoré");
            return;
        }
        let mut p = Player::default();
        p.open(&path).unwrap();
        let t0 = Instant::now();
        while p.frame.is_none() && t0.elapsed() < Duration::from_secs(5) {
            p.update();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(p.frame.is_some(), "pas d'image initiale");

        p.seek(10.0);
        p.play();
        let start = Instant::now();
        let mut frames = 0;
        while start.elapsed() < Duration::from_millis(1500) {
            p.update();
            if p.frame_dirty {
                frames += 1;
                p.frame_dirty = false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let t = p.time();
        let shown = p.frame.as_ref().unwrap().t;
        eprintln!("horloge {t:.3}, image {shown:.3}, {frames} images, audio {}", p.has_audio_output());
        assert!(t > 11.0 && t < 11.8, "horloge {t}");
        assert!((t - shown).abs() < 0.2, "désynchro {}", t - shown);
        assert!(frames > 20, "{frames} images");
        p.pause();
        let paused = p.time();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(paused, p.time());
    }
}
