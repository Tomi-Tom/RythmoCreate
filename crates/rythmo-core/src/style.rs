//! Apparence de la bande : couleurs, mise en page, police, préréglages.

use crate::project::Project;
use serde::{Deserialize, Serialize};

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

/// Police de la bande.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BandFont {
    /// Linéale droite (IBM Plex Sans SemiBold).
    #[default]
    Straight,
    /// Arrondie, plus ludique (Lilita One).
    Rounded,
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
    /// Couleur du texte pas encore prononcé (le texte prononcé prend la couleur du personnage).
    pub text_color: Rgba,
    /// Contour sombre autour des lettres.
    pub outline: bool,
    /// Multiplicateur de taille du texte.
    pub text_scale: f32,
    /// Écrasement horizontal maximal des lettres (1 = jamais, 0,72 = jusqu'à 72 % de la largeur).
    /// Au-delà, le mot rapetisse en gardant ses proportions, pour rester lisible.
    pub min_squash: f32,
    pub font: BandFont,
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
            pixels_per_second: 520.0,
            height_ratio: 0.28,
            sync_position: 0.25,
            lanes: 2,
            background: Rgba(23, 20, 42, 240),
            text_color: Rgba::WHITE,
            outline: true,
            text_scale: 1.0,
            min_squash: 0.72,
            font: BandFont::Straight,
            show_cuts: true,
            show_countdown: true,
            show_names: true,
            pulse: true,
            layout: Layout::Below,
        }
    }
}

/// Ambiance prête à l'emploi : style + palette des personnages.
pub struct Preset {
    pub name: &'static str,
    pub background: Rgba,
    pub text_color: Rgba,
    pub outline: bool,
    pub palette: [Rgba; 4],
}

pub const PRESETS: [Preset; 5] = [
    Preset {
        name: "Prune",
        background: Rgba(23, 20, 42, 240),
        text_color: Rgba::WHITE,
        outline: true,
        palette: [Rgba(255, 94, 98, 255), Rgba(64, 196, 255, 255), Rgba(255, 202, 40, 255), Rgba(124, 77, 255, 255)],
    },
    Preset {
        name: "Studio",
        background: Rgba(238, 234, 224, 250),
        text_color: Rgba(24, 20, 30, 255),
        outline: false,
        palette: [Rgba(200, 30, 60, 255), Rgba(20, 90, 200, 255), Rgba(0, 130, 90, 255), Rgba(150, 60, 170, 255)],
    },
    Preset {
        name: "Néon",
        background: Rgba(6, 6, 14, 235),
        text_color: Rgba(235, 255, 250, 255),
        outline: true,
        palette: [Rgba(255, 46, 170, 255), Rgba(0, 240, 255, 255), Rgba(180, 255, 60, 255), Rgba(255, 150, 0, 255)],
    },
    Preset {
        name: "Bonbon",
        background: Rgba(255, 236, 246, 245),
        text_color: Rgba(70, 30, 90, 255),
        outline: false,
        palette: [Rgba(255, 92, 160, 255), Rgba(70, 170, 255, 255), Rgba(255, 160, 40, 255), Rgba(60, 200, 140, 255)],
    },
    Preset {
        name: "Cinéma",
        background: Rgba(12, 12, 12, 210),
        text_color: Rgba(255, 244, 214, 255),
        outline: true,
        palette: [Rgba(255, 196, 60, 255), Rgba(230, 230, 230, 255), Rgba(255, 120, 80, 255), Rgba(120, 200, 255, 255)],
    },
];

impl Preset {
    pub fn apply(&self, project: &mut Project) {
        project.style.background = self.background;
        project.style.text_color = self.text_color;
        project.style.outline = self.outline;
        for (i, s) in project.speakers.iter_mut().enumerate() {
            s.color = self.palette[i % self.palette.len()];
        }
    }
}

