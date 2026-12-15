//! Modèle de données de RythmoCreate, indépendant de toute interface et de tout moteur.
//! Toutes les positions temporelles sont en secondes.

pub mod edit;
pub mod formats;
pub mod model;
pub mod project;
pub mod style;

pub type Seconds = f64;

pub use model::{Line, Speaker, Word};
pub use project::Project;
pub use style::{BandFont, Layout, Preset, Rgba, Style, PALETTE, PRESETS};
