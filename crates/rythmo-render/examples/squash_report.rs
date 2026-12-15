//! Part des mots qui rapetissent selon la vitesse, et vitesse conseillée.
//! Usage : squash_report <projet.json>...
use rythmo_core::Project;
use rythmo_render::Renderer;

fn main() {
    let r = Renderer::new();
    for path in std::env::args().skip(1) {
        let p = Project::load(&path).expect("projet");
        let mut style = p.style.clone();
        let line: Vec<String> = [300.0, 420.0, 500.0, 600.0, 700.0, 800.0]
            .iter()
            .map(|&pps| {
                style.pixels_per_second = pps;
                format!("{pps:.0}:{:.0}%", r.squash_ratio(&p, &style) * 100.0)
            })
            .collect();
        println!("{path} → {} | conseillé {:.0} px/s", line.join("  "), r.suggest_speed(&p, 0.03));
    }
}
