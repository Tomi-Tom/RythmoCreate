//! Moteur : accès média (ffmpeg), export, et (à venir) transcription / alignement.

pub mod export;
pub mod media;

pub use export::{export, Encoder, ExportOptions};
pub use media::{probe, MediaInfo};
