//! Mesure la vitesse de rendu de la bande (images/s, un seul fil).
//! Usage : bench_render <projet.json> [largeur]
use rythmo_core::Project;
use rythmo_render::Renderer;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let p = Project::load(&args[1]).expect("projet");
    let w: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1920);
    let (bw, bh) = Renderer::band_size(&p.style, w, w * 9 / 16);
    let r = Renderer::new();
    let mut pm = tiny_skia::Pixmap::new(bw, bh).unwrap();
    let n = 300;
    let t0 = std::time::Instant::now();
    for i in 0..n {
        r.render(&p, 5.0 + i as f64 / 25.0, &mut pm);
    }
    let dt = t0.elapsed().as_secs_f64();
    println!("{bw}×{bh} : {:.1} images/s ({:.2} ms/image)", n as f64 / dt, dt * 1000.0 / n as f64);
}
