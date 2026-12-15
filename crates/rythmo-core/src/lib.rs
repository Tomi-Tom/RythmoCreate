//! Modèle de projet RythmoCreate : personnages, répliques, mots horodatés, plans, style.
//! Toutes les positions temporelles sont en secondes.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub type Seconds = f64;

/// Couleur RGBA 8 bits (non prémultipliée).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const WHITE: Rgba = Rgba(255, 255, 255, 255);
    pub fn with_alpha(self, a: u8) -> Rgba {
        Rgba(self.0, self.1, self.2, a)
    }
}

/// Palette vive par défaut, attribuée aux personnages dans l'ordre.
pub const PALETTE: [Rgba; 8] = [
    Rgba(255, 94, 98, 255),   // corail
    Rgba(64, 196, 255, 255),  // ciel
    Rgba(255, 202, 40, 255),  // soleil
    Rgba(124, 77, 255, 255),  // violet
    Rgba(0, 230, 118, 255),   // menthe
    Rgba(255, 128, 171, 255), // rose
    Rgba(255, 145, 0, 255),   // orange
    Rgba(29, 233, 182, 255),  // turquoise
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Speaker {
    pub id: u32,
    pub name: String,
    pub color: Rgba,
    /// Piste (ligne horizontale) de la bande sur laquelle ce personnage est écrit.
    #[serde(default)]
    pub lane: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: Seconds,
    pub end: Seconds,
}

impl Word {
    pub fn duration(&self) -> Seconds {
        (self.end - self.start).max(0.0)
    }
}

/// Une réplique continue d'un personnage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Line {
    pub speaker: u32,
    pub words: Vec<Word>,
}

impl Line {
    pub fn start(&self) -> Seconds {
        self.words.first().map_or(0.0, |w| w.start)
    }
    pub fn end(&self) -> Seconds {
        self.words.last().map_or(0.0, |w| w.end)
    }
    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }
}

/// Où placer la bande par rapport à l'image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// Bande ajoutée sous l'image (l'image n'est pas masquée).
    #[default]
    Below,
    /// Bande superposée en bas de l'image.
    Overlay,
}

/// Options visuelles de la bande.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// Vitesse de défilement, en pixels par seconde (à 1920 px de large ; mis à l'échelle sinon).
    pub pixels_per_second: f32,
    /// Hauteur de la bande en fraction de la hauteur vidéo.
    pub height_ratio: f32,
    /// Position horizontale de la barre de synchro (0 = gauche, 1 = droite).
    pub sync_position: f32,
    /// Nombre de pistes (lignes) de texte.
    pub lanes: u32,
    pub background: Rgba,
    pub show_cuts: bool,
    pub show_countdown: bool,
    pub show_names: bool,
    /// Effet de « pulsation » du mot en cours.
    pub pulse: bool,
    pub layout: Layout,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            pixels_per_second: 420.0,
            height_ratio: 0.28,
            sync_position: 0.25,
            lanes: 2,
            background: Rgba(18, 16, 32, 235),
            show_cuts: true,
            show_countdown: true,
            show_names: true,
            pulse: true,
            layout: Layout::Below,
        }
    }
}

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
        let data = std::fs::read_to_string(path)?;
        let mut p: Project = serde_json::from_str(&data)?;
        p.normalize();
        Ok(p)
    }

    pub fn save(&self, path: impl AsRef<Path>) -> anyhow::Result<()> {
        std::fs::write(path, serde_json::to_string_pretty(self)?)?;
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
    fn roundtrip_json() {
        let mut p = Project::default();
        p.add_speaker("A");
        let json = serde_json::to_string(&p).unwrap();
        let q: Project = serde_json::from_str(&json).unwrap();
        assert_eq!(q.speakers.len(), 1);
    }
}
