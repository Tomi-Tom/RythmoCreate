//! Projet : média, locuteurs, répliques, plans et style. Format de fichier JSON versionné.

use crate::model::{Line, Speaker};
use crate::style::{Style, PALETTE};
use crate::Seconds;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Version du format de fichier (incrémentée à chaque changement incompatible).
pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Project {
    /// Chemin du média source.
    #[serde(default)]
    pub media: String,
    /// Code langue (« fr », « en »…).
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub speakers: Vec<Speaker>,
    #[serde(default)]
    pub lines: Vec<Line>,
    /// Changements de plan (secondes).
    #[serde(default)]
    pub cuts: Vec<Seconds>,
    #[serde(default)]
    pub style: Style,
}

impl Project {
    pub fn load(path: impl AsRef<Path>) -> anyhow::Result<Project> {
        Self::from_json(&std::fs::read_to_string(path)?)
    }

    pub fn from_json(data: &str) -> anyhow::Result<Project> {
        let value: serde_json::Value = serde_json::from_str(data)?;
        let version = value.get("version").and_then(|v| v.as_u64()).unwrap_or(0);
        if version > FORMAT_VERSION as u64 {
            anyhow::bail!("projet créé par une version plus récente de RythmoCreate (format {version}) : mettez le logiciel à jour");
        }
        let mut p: Project = serde_json::from_value(value)?;
        p.normalize();
        Ok(p)
    }

    pub fn to_json(&self) -> anyhow::Result<String> {
        let mut value = serde_json::to_value(self)?;
        value["version"] = FORMAT_VERSION.into();
        Ok(serde_json::to_string_pretty(&value)?)
    }

    /// Enregistre de façon atomique (fichier temporaire puis renommage) : pas de projet corrompu
    /// en cas de coupure pendant l'écriture.
    pub fn save(&self, path: impl AsRef<Path>) -> anyhow::Result<()> {
        let path = path.as_ref();
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.to_json()?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn speaker(&self, id: u32) -> Option<&Speaker> {
        self.speakers.iter().find(|s| s.id == id)
    }

    /// Ajoute un personnage avec une couleur de la palette.
    pub fn add_speaker(&mut self, name: impl Into<String>) -> u32 {
        let id = self.speakers.iter().map(|s| s.id + 1).max().unwrap_or(0);
        let n = self.speakers.len();
        self.speakers.push(Speaker {
            id,
            name: name.into(),
            color: PALETTE[n % PALETTE.len()],
            lane: n as u32 % self.style.lanes.max(1),
        });
        id
    }

    /// Applique une étiquette de locuteur par réplique (0, 1, 2… par ordre d'apparition).
    /// Les noms et couleurs déjà choisis sont conservés par rang ; les noms génériques sont
    /// renumérotés.
    pub fn apply_speaker_labels(&mut self, labels: &[usize]) {
        let k = labels.iter().max().map_or(1, |m| m + 1);
        let lanes = self.style.lanes.max(1);
        let old = std::mem::take(&mut self.speakers);
        let generic = |n: &str| n.is_empty() || n.starts_with("Voix ") || n.starts_with("Locuteur ");
        self.speakers = (0..k)
            .map(|s| Speaker {
                id: s as u32,
                name: old.get(s).map(|o| o.name.clone()).filter(|n| !generic(n)).unwrap_or_else(|| format!("Locuteur {}", s + 1)),
                color: old.get(s).map(|o| o.color).unwrap_or(PALETTE[s % PALETTE.len()]),
                lane: old.get(s).map(|o| o.lane).unwrap_or(s as u32 % lanes),
            })
            .collect();
        for (line, l) in self.lines.iter_mut().zip(labels) {
            line.speaker = *l as u32;
        }
    }

    /// Trie les répliques et mots, corrige les bornes incohérentes.
    pub fn normalize(&mut self) {
        for line in &mut self.lines {
            line.words.retain(|w| !w.text.trim().is_empty());
            line.words.sort_by(|a, b| a.start.total_cmp(&b.start));
            for w in &mut line.words {
                if w.end < w.start {
                    w.end = w.start;
                }
            }
        }
        self.lines.retain(|l| !l.words.is_empty());
        self.lines.sort_by(|a, b| a.start().total_cmp(&b.start()));
        self.cuts.sort_by(|a, b| a.total_cmp(b));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Word;

    #[test]
    fn normalize_sorts_and_fixes() {
        let mut p = Project::default();
        let s = p.add_speaker("A");
        p.lines.push(Line {
            speaker: s,
            words: vec![
                Word { text: "b".into(), start: 2.0, end: 1.5 },
                Word { text: "a".into(), start: 1.0, end: 1.4 },
                Word { text: " ".into(), start: 0.0, end: 0.1 },
            ],
        });
        p.normalize();
        let w = &p.lines[0].words;
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].text, "a");
        assert_eq!(w[1].end, 2.0);
    }

    #[test]
    fn speaker_labels_keep_custom_names() {
        let mut p = Project::default();
        let a = p.add_speaker("Alice");
        p.add_speaker("Voix 2");
        let w = |t: f64| Word { text: "x".into(), start: t, end: t + 0.1 };
        p.lines = vec![Line { speaker: a, words: vec![w(0.0)] }, Line { speaker: a, words: vec![w(1.0)] }, Line { speaker: a, words: vec![w(2.0)] }];
        p.apply_speaker_labels(&[0, 1, 2]);
        let names: Vec<_> = p.speakers.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Alice", "Locuteur 2", "Locuteur 3"]);
        assert_eq!(p.lines[2].speaker, 2);
    }

    #[test]
    fn roundtrip_json() {
        let mut p = Project::default();
        p.add_speaker("A");
        let json = serde_json::to_string(&p).unwrap();
        let q: Project = serde_json::from_str(&json).unwrap();
        assert_eq!(q.speakers.len(), 1);
    }
}

