//! Moteur : accès média (ffmpeg), transcription, export.

pub mod align;
pub mod audio;
pub mod export;
pub mod media;
pub mod models;
pub mod pipeline;
pub mod separate;
pub mod speakers;
pub mod transcribe;

pub use export::{export, Encoder, ExportOptions};
pub use media::{probe, MediaInfo};
pub use pipeline::{analyze, AnalyzeOptions, Stage};
pub use transcribe::{transcribe, Progress, TranscribeOptions};
