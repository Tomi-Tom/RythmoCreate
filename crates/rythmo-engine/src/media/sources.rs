//! Sources d'entrée : fichier local ou adresse web (YouTube, etc.) téléchargée via `yt-dlp`.
//!
//! `yt-dlp` est un outil libre externe, optionnel : s'il est absent, seules les vidéos locales
//! sont acceptées. L'utilisateur reste responsable du respect des droits et des conditions des sites.

use crate::task::Task;
use anyhow::{bail, Context, Result};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Binaire yt-dlp (surchargeable par `RYTHMO_YTDLP`).
pub fn ytdlp_bin() -> String {
    super::tool("RYTHMO_YTDLP", "yt-dlp")
}

pub fn is_url(input: &str) -> bool {
    let s = input.trim();
    s.starts_with("http://") || s.starts_with("https://")
}

/// Vrai si yt-dlp est utilisable.
pub fn ytdlp_available() -> bool {
    Command::new(ytdlp_bin()).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// Dossier où sont rangées les vidéos téléchargées.
pub fn downloads_dir() -> PathBuf {
    dirs::video_dir().or_else(dirs::download_dir).unwrap_or_else(std::env::temp_dir).join("RythmoCreate")
}

/// Extrait le pourcentage d'une ligne de progression yt-dlp (« [download]  42.3% of … »).
fn parse_percent(line: &str) -> Option<f32> {
    let rest = line.trim().strip_prefix("[download]")?;
    let pct = rest.split_whitespace().next()?.strip_suffix('%')?;
    pct.parse::<f32>().ok().map(|p| p / 100.0)
}

/// Télécharge une vidéo (≤ 1080p, son compris) et renvoie le chemin du fichier obtenu.
pub fn download(url: &str, dest: &Path, task: &mut Task) -> Result<PathBuf> {
    if !ytdlp_available() {
        bail!("yt-dlp est introuvable : installez-le (https://github.com/yt-dlp/yt-dlp) pour ouvrir des adresses web");
    }
    std::fs::create_dir_all(dest)?;
    task.step("Téléchargement de la vidéo…", Some(0.0))?;
    let mut cmd = Command::new(ytdlp_bin());
    // Comportement verrouillé : aucun fichier de configuration ni greffon de l'utilisateur (qui
    // pourraient ajouter --exec), aucun composant distant, aucun cookie de navigateur, et le ffmpeg
    // vérifié fourni avec RythmoCreate pour l'assemblage.
    cmd.args(["--ignore-config", "--no-plugin-dirs", "--no-remote-components", "--no-cookies-from-browser", "--no-exec"]);
    let ffmpeg = super::ffmpeg_bin();
    if Path::new(&ffmpeg).is_absolute() {
        cmd.args(["--ffmpeg-location", &ffmpeg]);
    }
    let mut child = cmd
        .args(["--newline", "--no-playlist", "-f", "bv*[height<=1080]+ba/b[height<=1080]/b", "--merge-output-format", "mkv", "-o", "%(title).80s [%(id)s].%(ext)s", "--print", "after_move:filepath", "-P"])
        .arg(dest)
        .arg(url.trim())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("impossible de lancer yt-dlp")?;
    let stdout = child.stdout.take().context("sortie yt-dlp")?;
    let mut path = None;
    for line in BufReader::new(stdout).lines() {
        let line = line?;
        if let Some(f) = parse_percent(&line) {
            if task.step(format!("Téléchargement de la vidéo ({:.0} %)", f * 100.0), Some(f)).is_err() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(crate::task::Cancelled.into());
            }
        } else if !line.starts_with('[') && Path::new(line.trim()).exists() {
            path = Some(PathBuf::from(line.trim()));
        }
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("yt-dlp a échoué : {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("erreur inconnue"));
    }
    path.context("yt-dlp n'a pas indiqué le fichier téléchargé")
}

/// Résout une entrée utilisateur (chemin ou adresse) en fichier local.
pub fn resolve(input: &str, task: &mut Task) -> Result<PathBuf> {
    if is_url(input) {
        return download(input, &downloads_dir(), task);
    }
    let p = PathBuf::from(input.trim());
    if !p.exists() {
        bail!("fichier introuvable : {}", p.display());
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_progress() {
        assert!(is_url("https://www.youtube.com/watch?v=x"));
        assert!(!is_url("/home/film.mkv"));
        assert_eq!(parse_percent("[download]  42.5% of ~ 10.00MiB at 1.00MiB/s"), Some(0.425));
        assert_eq!(parse_percent("[Merger] Merging formats"), None);
    }
}
