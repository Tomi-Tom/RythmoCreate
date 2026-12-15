//! Forme d'onde de la piste audio, calculée en arrière-plan pour la timeline.

use rythmo_engine::media::{ffmpeg_bin, SAFE_INPUT};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// Forme d'onde : amplitude max par tranche de 10 ms (0-255), calculée en arrière-plan.
pub const PEAKS_PER_SEC: f64 = 100.0;

pub fn spawn(path: PathBuf, track: usize) -> Arc<Mutex<Vec<u8>>> {
    let peaks = Arc::new(Mutex::new(Vec::new()));
    let out = peaks.clone();
    std::thread::spawn(move || {
        let Ok(mut child) = Command::new(ffmpeg_bin())
            .args(["-v", "error", "-nostdin"])
            .args(SAFE_INPUT)
            .arg("-i")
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
