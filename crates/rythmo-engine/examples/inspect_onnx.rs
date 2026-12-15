//! Affiche les entrées / sorties / métadonnées d'un modèle ONNX (outil de développement).
fn main() {
    let path = std::env::args().nth(1).expect("chemin du modèle");
    let env = ort::init().build().unwrap();
    let s = ort::session::Session::builder(&env).unwrap().commit_from_file(&path).unwrap();
    for i in s.inputs() {
        println!("entrée  {:?}", i);
    }
    for o in s.outputs() {
        println!("sortie  {:?}", o);
    }
    if let Ok(m) = s.metadata() {
        for k in ["framework", "language", "sample_rate", "output_dim", "normalize_samples", "feature_normalize_type", "comment", "url"] {
            if let Some(v) = m.custom(k) {
                println!("meta {k} = {v}");
            }
        }
    };
}
