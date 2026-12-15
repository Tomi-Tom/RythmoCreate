//! Formats d'échange de texte horodaté (sous-titres).
//!
//! Ajouter un format = un module avec `parse` / `write`, puis une entrée dans [`SubtitleFormat`].

pub mod srt;

use crate::project::Project;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtitleFormat {
    Srt,
    WebVtt,
}

impl SubtitleFormat {
    pub const ALL: [SubtitleFormat; 2] = [SubtitleFormat::Srt, SubtitleFormat::WebVtt];

    pub fn extension(self) -> &'static str {
        match self {
            SubtitleFormat::Srt => "srt",
            SubtitleFormat::WebVtt => "vtt",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SubtitleFormat::Srt => "SubRip (.srt)",
            SubtitleFormat::WebVtt => "WebVTT (.vtt)",
        }
    }

    pub fn from_path(path: &std::path::Path) -> Option<SubtitleFormat> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "srt" => Some(SubtitleFormat::Srt),
            "vtt" => Some(SubtitleFormat::WebVtt),
            _ => None,
        }
    }

    /// Lit des sous-titres et renvoie les répliques (mots répartis dans chaque sous-titre,
    /// à recaler ensuite sur l'audio).
    pub fn parse(self, text: &str) -> anyhow::Result<Vec<crate::Line>> {
        // WebVTT : même structure que SRT une fois l'en-tête ignoré (séparateur décimal « . »).
        srt::parse(text)
    }

    pub fn write(self, project: &Project, opts: &srt::WriteOptions) -> String {
        match self {
            SubtitleFormat::Srt => srt::write(project, opts, false),
            SubtitleFormat::WebVtt => srt::write(project, opts, true),
        }
    }
}
