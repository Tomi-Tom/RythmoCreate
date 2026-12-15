//! Éléments du texte : locuteurs, répliques, mots horodatés.

use crate::style::Rgba;
use crate::Seconds;
use serde::{Deserialize, Serialize};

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
    /// Réplique dont les mots sont répartis sur [start, end] proportionnellement à leur longueur
    /// (timing approximatif, à recaler ensuite sur l'audio).
    pub fn from_text(speaker: u32, text: &str, start: Seconds, end: Seconds) -> Line {
        let words: Vec<&str> = text.split_whitespace().collect();
        let weight = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).count().max(1) as f64 + 1.0;
        let total: f64 = words.iter().map(|w| weight(w)).sum();
        let mut t = start;
        let words = words
            .iter()
            .map(|w| {
                let d = (end - start).max(0.0) * weight(w) / total.max(1e-9);
                let word = Word { text: (*w).to_string(), start: t, end: t + d * 0.92 };
                t += d;
                word
            })
            .collect();
        Line { speaker, words }
    }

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

