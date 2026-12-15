//! Moteur de RythmoCreate.
//!
//! - [`task`] : progression et annulation communes à toutes les opérations longues.
//! - [`models`] : catalogue des modèles téléchargeables et chargement ONNX.
//! - [`media`] : accès aux médias via ffmpeg (infos, audio, changements de plan).
//! - [`stages`] : étapes d'analyse derrière des traits interchangeables.
//! - [`pipeline`] : assemblage des étapes (analyse, réidentification, recalage).
//! - [`export`] : rendu de la bande et encodage vidéo.

pub mod export;
pub mod media;
pub mod models;
pub mod pipeline;
pub mod stages;
pub mod task;

pub use export::{export, Encoder, ExportOptions};
pub use media::{audio, probe, AudioSource, MediaInfo};
pub use pipeline::{analyze, identify_speakers, realign, realign_range, write_stem, AnalyzeOptions};
pub use stages::separate::Stem;
pub use task::{is_cancelled, Cancelled, Progress, Task};
