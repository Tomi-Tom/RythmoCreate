//! SubRip (.srt) et WebVTT (.vtt).

use crate::model::{Line, Word};
use crate::project::Project;
use crate::Seconds;
use anyhow::{bail, Result};

/// Lit « HH:MM:SS,mmm » ou « HH:MM:SS.mmm » (heures facultatives en WebVTT).
fn parse_time(s: &str) -> Option<Seconds> {
    let s = s.trim().split_whitespace().next()?;
    let (hms, ms) = s.rsplit_once([',', '.'])?;
    let parts: Vec<&str> = hms.split(':').collect();
    let (h, m, sec) = match parts.as_slice() {
        [h, m, s] => (h.parse::<f64>().ok()?, m.parse::<f64>().ok()?, s.parse::<f64>().ok()?),
        [m, s] => (0.0, m.parse::<f64>().ok()?, s.parse::<f64>().ok()?),
        _ => return None,
    };
    let ms: f64 = format!("0.{ms}").parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec + ms)
}

fn fmt_time(t: Seconds, vtt: bool) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    let sep = if vtt { '.' } else { ',' };
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, (ms / 60_000) % 60, (ms / 1000) % 60, ms % 1000)
}

/// Retire balises HTML (`<i>`), styles ASS (`{\an8}`) et espaces superflus.
fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut depth_tag = false;
    let mut depth_brace = false;
    for c in text.chars() {
        match c {
            '<' => depth_tag = true,
            '>' if depth_tag => depth_tag = false,
            '{' => depth_brace = true,
            '}' if depth_brace => depth_brace = false,
            _ if depth_tag || depth_brace => {}
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Répartit les mots d'un texte sur [start, end] proportionnellement à leur longueur.
fn spread(text: &str, start: Seconds, end: Seconds) -> Vec<Word> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let weight = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).count().max(1) as f64 + 1.0;
    let total: f64 = words.iter().map(|w| weight(w)).sum();
    let mut t = start;
    words
        .iter()
        .map(|w| {
            let d = (end - start) * weight(w) / total.max(1e-9);
            let word = Word { text: (*w).to_string(), start: t, end: t + d * 0.92 };
            t += d;
            word
        })
        .collect()
}

/// Lit un fichier SRT ou WebVTT. Les répliques à tiret (« - Salut / - Bonjour ») sont séparées.
pub fn parse(text: &str) -> Result<Vec<Line>> {
    let text = text.replace("\r\n", "\n").replace('\u{feff}', "");
    let mut lines = Vec::new();
    for block in text.split("\n\n") {
        let rows: Vec<&str> = block.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let Some(ti) = rows.iter().position(|r| r.contains("-->")) else { continue };
        let (a, b) = rows[ti].split_once("-->").unwrap();
        let (Some(start), Some(end)) = (parse_time(a), parse_time(b)) else { continue };
        if end <= start {
            continue;
        }
        let body: Vec<String> = rows[ti + 1..].iter().map(|r| clean(r)).filter(|r| !r.is_empty()).collect();
        if body.is_empty() {
            continue;
        }
        // Dialogue à tirets : une réplique par interlocuteur, temps partagé selon la longueur.
        let dashed = body.len() > 1 && body.iter().all(|r| r.starts_with('-') || r.starts_with('–'));
        let parts: Vec<String> = if dashed {
            body.iter().map(|r| r.trim_start_matches(['-', '–']).trim().to_string()).collect()
        } else {
            vec![body.join(" ")]
        };
        let total: usize = parts.iter().map(|p| p.len().max(1)).sum();
        let mut t = start;
        for p in parts {
            let d = (end - start) * p.len().max(1) as f64 / total as f64;
            let words = spread(&p, t, t + d);
            if !words.is_empty() {
                lines.push(Line { speaker: 0, words });
            }
            t += d;
        }
    }
    if lines.is_empty() {
        bail!("aucun sous-titre reconnu");
    }
    Ok(lines)
}

/// Options d'écriture.
#[derive(Debug, Clone)]
pub struct WriteOptions {
    /// Préfixer chaque réplique du nom du locuteur.
    pub speaker_names: bool,
    /// Longueur maximale d'un sous-titre (caractères) avant découpe.
    pub max_chars: usize,
    /// Durée maximale d'un sous-titre (s) avant découpe.
    pub max_duration: Seconds,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions { speaker_names: false, max_chars: 84, max_duration: 7.0 }
    }
}

/// Écrit les répliques en SRT (ou WebVTT si `vtt`).
pub fn write(project: &Project, opts: &WriteOptions, vtt: bool) -> String {
    let mut out = String::new();
    if vtt {
        out.push_str("WEBVTT\n\n");
    }
    let mut n = 0;
    for line in &project.lines {
        // Découpe des longues répliques en sous-titres lisibles.
        let mut chunk: Vec<&Word> = Vec::new();
        let flush = |chunk: &mut Vec<&Word>, out: &mut String, n: &mut usize| {
            if chunk.is_empty() {
                return;
            }
            *n += 1;
            let mut text = chunk.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            if opts.speaker_names {
                if let Some(s) = project.speaker(line.speaker) {
                    text = format!("{} : {text}", s.name);
                }
            }
            if !vtt {
                out.push_str(&format!("{n}\n"));
            }
            out.push_str(&format!("{} --> {}\n{text}\n\n", fmt_time(chunk[0].start, vtt), fmt_time(chunk[chunk.len() - 1].end, vtt)));
            chunk.clear();
        };
        for w in &line.words {
            let len: usize = chunk.iter().map(|c| c.text.len() + 1).sum::<usize>() + w.text.len();
            let dur = chunk.first().map_or(0.0, |f| w.end - f.start);
            if !chunk.is_empty() && (len > opts.max_chars || dur > opts.max_duration) {
                flush(&mut chunk, &mut out, &mut n);
            }
            chunk.push(w);
        }
        flush(&mut chunk, &mut out, &mut n);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "1\n00:00:01,000 --> 00:00:03,000\n<i>Bonjour tout</i> le monde\n\n2\n00:00:04,500 --> 00:00:06,000\n- Salut !\n- Ça va ?\n\n";

    #[test]
    fn parse_srt() {
        let lines = parse(SAMPLE).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text(), "Bonjour tout le monde");
        assert!((lines[0].start() - 1.0).abs() < 1e-9 && lines[0].end() <= 3.0);
        assert_eq!(lines[1].text(), "Salut !");
        assert_eq!(lines[2].text(), "Ça va ?");
        assert!(lines[2].start() > lines[1].start());
    }

    #[test]
    fn parse_vtt() {
        let lines = parse("WEBVTT\n\n00:01.000 --> 00:02.500\nHello\n").unwrap();
        assert_eq!(lines.len(), 1);
        assert!((lines[0].start() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn roundtrip() {
        let mut p = Project::default();
        p.add_speaker("Alice");
        p.lines = parse(SAMPLE).unwrap();
        let text = write(&p, &WriteOptions { speaker_names: true, ..Default::default() }, false);
        assert!(text.starts_with("1\n00:00:01,000 --> "));
        assert!(text.contains("Alice : Bonjour tout le monde"));
        let again = parse(&text).unwrap();
        assert_eq!(again.len(), 3);
    }
}
