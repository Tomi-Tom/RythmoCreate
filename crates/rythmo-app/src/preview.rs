//! Dialogue d'exemple animé en boucle pour l'aperçu du style.

use rythmo_core::{Line, Project, Seconds, Speaker, Word, PALETTE};

/// Une phrase d'exemple : (personnage, [(mot, début, fin)]) relatifs au début du cycle.
type Sample = (usize, &'static [(&'static str, f64, f64)]);

const DIALOGUE: &[Sample] = &[
    (0, &[("Tu", 0.4, 0.55), ("crois", 0.6, 0.95), ("qu'on", 1.0, 1.25), ("va", 1.3, 1.45), ("y", 1.5, 1.58), ("arriver", 1.62, 2.2), ("?", 2.2, 2.3)]),
    (1, &[("Nooooon", 2.6, 3.7), ("!", 3.7, 3.8)]),
    (1, &[("Enfin…", 4.1, 4.6), ("peut-être.", 4.7, 5.4)]),
    (0, &[("Bon,", 5.0, 5.3), ("on", 5.45, 5.6), ("y", 5.65, 5.72), ("va", 5.75, 6.1), ("!", 6.1, 6.2)]),
];
pub const DIALOGUE_PERIOD: f64 = 7.0;

fn build(samples: &[Sample], speakers: &[u32], period: f64, around: Seconds) -> Vec<Line> {
    let cycle = (around / period).floor();
    let mut lines = Vec::new();
    for k in -1..=1 {
        let base = (cycle + k as f64) * period;
        for (who, words) in samples {
            lines.push(Line {
                speaker: speakers[*who % speakers.len()],
                words: words.iter().map(|&(t, a, b)| Word { text: t.into(), start: base + a, end: base + b }).collect(),
            });
        }
    }
    lines
}

/// Projet d'exemple reprenant le style et les personnages du projet réel.
pub fn dialogue_project(project: &Project, t: Seconds) -> Project {
    let mut p = Project { style: project.style.clone(), ..Default::default() };
    p.speakers = project.speakers.iter().take(2).cloned().collect();
    while p.speakers.len() < 2 {
        let n = p.speakers.len();
        p.speakers.push(Speaker { id: 1000 + n as u32, name: ["Alice", "Bob"][n].into(), color: PALETTE[n], lane: n as u32 });
    }
    // Deux pistes pour montrer la mise en page multi-personnages.
    let lanes = p.style.lanes.max(1);
    for (i, s) in p.speakers.iter_mut().enumerate() {
        s.lane = i as u32 % lanes;
    }
    let ids: Vec<u32> = p.speakers.iter().map(|s| s.id).collect();
    p.lines = build(DIALOGUE, &ids, DIALOGUE_PERIOD, t);
    p.cuts = (-1..=1).map(|k| ((t / DIALOGUE_PERIOD).floor() + k as f64) * DIALOGUE_PERIOD + 3.95).collect();
    p
}
