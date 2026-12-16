//! Opérations d'édition sur un projet, indépendantes de l'interface (testables).
//! Chaque opération renvoie la nouvelle sélection.

use crate::model::{Line, Word};
use crate::project::Project;
use crate::Seconds;

/// Position dans le projet : une réplique, et éventuellement un mot de cette réplique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Selection {
    pub line: Option<usize>,
    pub word: Option<usize>,
}

impl Selection {
    pub fn word(line: usize, word: usize) -> Self {
        Selection { line: Some(line), word: Some(word) }
    }

    /// Ramène la sélection dans les bornes du projet.
    pub fn clamp(self, p: &Project) -> Self {
        match self.line {
            Some(l) if l < p.lines.len() => Selection { line: Some(l), word: self.word.filter(|&w| w < p.lines[l].words.len()) },
            _ => Selection::default(),
        }
    }
}

/// Ajoute un mot à l'instant `t` : dans la réplique sélectionnée si elle est proche, sinon dans
/// une nouvelle réplique du locuteur `speaker`.
pub fn add_word(p: &mut Project, sel: Selection, t: Seconds, text: &str, speaker: u32) -> Selection {
    let word = Word { text: text.into(), start: t, end: t + 0.4 };
    let target = sel.line.filter(|&l| l < p.lines.len() && t >= p.lines[l].start() - 2.0 && t <= p.lines[l].end() + 2.0);
    match target {
        Some(l) => {
            let words = &mut p.lines[l].words;
            let pos = words.iter().position(|w| w.start > t).unwrap_or(words.len());
            words.insert(pos, word);
            Selection::word(l, pos)
        }
        None => {
            let pos = p.lines.iter().position(|l| l.start() > t).unwrap_or(p.lines.len());
            p.lines.insert(pos, Line { speaker, words: vec![word] });
            Selection::word(pos, 0)
        }
    }
}

/// Supprime le mot sélectionné (ou la réplique entière si aucun mot n'est sélectionné).
pub fn delete(p: &mut Project, sel: Selection) -> Selection {
    let Some(l) = sel.line.filter(|&l| l < p.lines.len()) else { return Selection::default() };
    match sel.word.filter(|&w| w < p.lines[l].words.len()) {
        Some(w) => {
            p.lines[l].words.remove(w);
            if p.lines[l].words.is_empty() {
                p.lines.remove(l);
                Selection::default()
            } else {
                Selection::word(l, w.min(p.lines[l].words.len() - 1))
            }
        }
        None => {
            p.lines.remove(l);
            Selection::default()
        }
    }
}

/// Coupe la réplique avant le mot sélectionné, qui commence une nouvelle réplique.
pub fn split_line(p: &mut Project, sel: Selection) -> Selection {
    let (Some(l), Some(w)) = (sel.line, sel.word) else { return sel };
    if l >= p.lines.len() || w == 0 || w >= p.lines[l].words.len() {
        return sel;
    }
    let rest = p.lines[l].words.split_off(w);
    let speaker = p.lines[l].speaker;
    p.lines.insert(l + 1, Line { speaker, words: rest });
    Selection::word(l + 1, 0)
}

/// Fusionne la réplique sélectionnée avec la précédente.
pub fn merge_with_previous(p: &mut Project, sel: Selection) -> Selection {
    let Some(l) = sel.line.filter(|&l| l > 0 && l < p.lines.len()) else { return sel };
    let line = p.lines.remove(l);
    let prev = &mut p.lines[l - 1];
    let offset = prev.words.len();
    prev.words.extend(line.words);
    Selection { line: Some(l - 1), word: sel.word.map(|w| w + offset) }
}

/// Attribue la réplique sélectionnée à un locuteur. Renvoie vrai si quelque chose a changé.
pub fn set_speaker(p: &mut Project, sel: Selection, speaker: u32) -> bool {
    match sel.line.and_then(|l| p.lines.get_mut(l)) {
        Some(line) if line.speaker != speaker => {
            line.speaker = speaker;
            true
        }
        _ => false,
    }
}

/// Remplace le texte d'une réplique. Si le nombre de mots est inchangé, le timing de chaque mot
/// est conservé ; sinon les mots sont répartis sur la durée de la réplique (à recaler ensuite).
/// Renvoie vrai si le timing a été recalculé.
pub fn set_line_text(p: &mut Project, line: usize, text: &str) -> bool {
    let Some(l) = p.lines.get_mut(line) else { return false };
    let new: Vec<&str> = text.split_whitespace().collect();
    if new.is_empty() {
        return false;
    }
    if new.len() == l.words.len() {
        for (w, t) in l.words.iter_mut().zip(new) {
            w.text = t.to_string();
        }
        false
    } else {
        *l = Line::from_text(l.speaker, text, l.start(), l.end());
        true
    }
}

/// Remplace le texte d'un mot. Si plusieurs mots sont saisis, le mot est découpé et la durée
/// d'origine répartie entre eux (jamais un « mot » contenant des espaces). Renvoie la sélection.
pub fn set_word_text(p: &mut Project, sel: Selection, text: &str) -> Selection {
    let (Some(l), Some(w)) = (sel.line, sel.word) else { return sel };
    let Some(line) = p.lines.get_mut(l) else { return sel };
    if w >= line.words.len() {
        return sel;
    }
    let parts: Vec<&str> = text.split_whitespace().collect();
    match parts.len() {
        0 => {
            line.words.remove(w);
            if line.words.is_empty() {
                p.lines.remove(l);
                return Selection::default();
            }
            Selection::word(l, w.min(line.words.len() - 1))
        }
        1 => {
            line.words[w].text = parts[0].to_string();
            sel
        }
        _ => {
            let old = line.words.remove(w);
            let pieces = Line::from_text(line.speaker, text, old.start, old.end).words;
            for (k, piece) in pieces.into_iter().enumerate() {
                line.words.insert(w + k, piece);
            }
            sel
        }
    }
}

/// Place une réplique sur [start, end] : les mots suivent proportionnellement
/// (changer seulement le début déplace la réplique, changer la fin l'étire ou la resserre).
pub fn set_line_timing(p: &mut Project, line: usize, start: Seconds, end: Seconds) {
    let Some(l) = p.lines.get_mut(line) else { return };
    let (s0, e0) = (l.start(), l.end());
    let (start, end) = (start.max(0.0), end.max(start.max(0.0) + 0.05));
    let k = if e0 > s0 { (end - start) / (e0 - s0) } else { 1.0 };
    for w in &mut l.words {
        w.start = start + (w.start - s0) * k;
        w.end = start + (w.end - s0) * k;
    }
    p.normalize();
}

/// Indices des répliques contenant `find` (insensible à la casse si `ignore_case`).
pub fn find_lines(p: &Project, find: &str, ignore_case: bool) -> Vec<usize> {
    if find.is_empty() {
        return Vec::new();
    }
    let needle = if ignore_case { find.to_lowercase() } else { find.to_string() };
    (0..p.lines.len())
        .filter(|&i| {
            let t = p.lines[i].text();
            if ignore_case { t.to_lowercase().contains(&needle) } else { t.contains(&needle) }
        })
        .collect()
}

/// Remplace `find` par `replace` dans toutes les répliques. Renvoie le nombre de répliques modifiées.
/// Le timing des mots est conservé quand leur nombre ne change pas.
pub fn replace_all(p: &mut Project, find: &str, replace: &str, ignore_case: bool) -> usize {
    let lines = find_lines(p, find, ignore_case);
    for &i in &lines {
        let text = p.lines[i].text();
        let new = if ignore_case { replace_ci(&text, find, replace) } else { text.replace(find, replace) };
        set_line_text(p, i, &new);
    }
    lines.len()
}

/// Remplacement insensible à la casse (préserve le reste du texte tel quel).
fn replace_ci(text: &str, find: &str, replace: &str) -> String {
    let lower = text.to_lowercase();
    let needle = find.to_lowercase();
    // Correspondance d'indices sûre seulement si la mise en minuscules garde les longueurs.
    if lower.len() != text.len() {
        return text.replace(find, replace);
    }
    let mut out = String::new();
    let mut i = 0;
    while let Some(pos) = lower[i..].find(&needle) {
        out.push_str(&text[i..i + pos]);
        out.push_str(replace);
        i += pos + needle.len();
    }
    out.push_str(&text[i..]);
    out
}

/// Supprime un locuteur ; ses répliques passent au premier locuteur restant.
pub fn remove_speaker(p: &mut Project, index: usize) {
    if index >= p.speakers.len() {
        return;
    }
    let id = p.speakers.remove(index).id;
    if let Some(first) = p.speakers.first().map(|s| s.id) {
        for l in &mut p.lines {
            if l.speaker == id {
                l.speaker = first;
            }
        }
    }
}

/// Mot suivant (ou précédent) dans l'ordre du texte, en passant d'une réplique à l'autre.
pub fn step_word(p: &Project, sel: Selection, forward: bool) -> Selection {
    let flat: Vec<(usize, usize)> = p.lines.iter().enumerate().flat_map(|(l, line)| (0..line.words.len()).map(move |w| (l, w))).collect();
    if flat.is_empty() {
        return Selection::default();
    }
    let cur = match (sel.line, sel.word) {
        (Some(l), Some(w)) => flat.iter().position(|&x| x == (l, w)),
        (Some(l), None) => flat.iter().position(|&(fl, _)| fl == l),
        _ => None,
    };
    let next = match (cur, forward) {
        (None, true) => 0,
        (None, false) => flat.len() - 1,
        (Some(i), true) => (i + 1).min(flat.len() - 1),
        (Some(i), false) => i.saturating_sub(1),
    };
    Selection::word(flat[next].0, flat[next].1)
}

/// Décale le mot sélectionné de `delta` secondes, sans chevaucher ses voisins.
pub fn nudge_word(p: &mut Project, sel: Selection, delta: Seconds) -> bool {
    let (Some(l), Some(w)) = (sel.line, sel.word) else { return false };
    let Some(line) = p.lines.get_mut(l) else { return false };
    if w >= line.words.len() {
        return false;
    }
    let prev_end = if w > 0 { line.words[w - 1].end } else { 0.0 };
    let next_start = line.words.get(w + 1).map_or(Seconds::INFINITY, |n| n.start);
    let word = &mut line.words[w];
    let len = word.end - word.start;
    let start = (word.start + delta).clamp(prev_end, (next_start - len).max(prev_end));
    let changed = (start - word.start).abs() > 1e-9;
    word.start = start;
    word.end = start + len;
    changed
}

/// Décale tout le texte d'un intervalle (correction d'une désynchronisation globale).
pub fn shift(p: &mut Project, from: Seconds, to: Seconds, delta: Seconds) {
    for line in &mut p.lines {
        for w in &mut line.words {
            if w.start >= from && w.start < to {
                w.start = (w.start + delta).max(0.0);
                w.end = (w.end + delta).max(w.start);
            }
        }
    }
    p.normalize();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let mut p = Project::default();
        let a = p.add_speaker("A");
        let w = |t: &str, s: f64| Word { text: t.into(), start: s, end: s + 0.3 };
        p.lines = vec![Line { speaker: a, words: vec![w("un", 1.0), w("deux", 1.5), w("trois", 2.0)] }, Line { speaker: a, words: vec![w("quatre", 10.0)] }];
        p
    }

    #[test]
    fn split_then_merge_restores() {
        let mut p = project();
        let s = split_line(&mut p, Selection::word(0, 1));
        assert_eq!(p.lines.len(), 3);
        assert_eq!(p.lines[1].text(), "deux trois");
        let s = merge_with_previous(&mut p, s);
        assert_eq!(p.lines[0].text(), "un deux trois");
        assert_eq!(s, Selection::word(0, 1));
    }

    #[test]
    fn add_word_inside_or_new_line() {
        let mut p = project();
        let s = add_word(&mut p, Selection::word(0, 0), 1.7, "x", 0);
        assert_eq!(s, Selection::word(0, 2));
        let s = add_word(&mut p, Selection::default(), 5.0, "y", 0);
        assert_eq!(s, Selection::word(1, 0));
        assert_eq!(p.lines.len(), 3);
    }

    #[test]
    fn delete_last_word_removes_line() {
        let mut p = project();
        let s = delete(&mut p, Selection::word(1, 0));
        assert_eq!(p.lines.len(), 1);
        assert_eq!(s, Selection::default());
    }

    #[test]
    fn line_text_keeps_or_spreads_timing() {
        let mut p = project();
        assert!(!set_line_text(&mut p, 0, "one two three"));
        assert_eq!(p.lines[0].words[1].start, 1.5);
        assert!(set_line_text(&mut p, 0, "un deux trois quatre"));
        let l = &p.lines[0];
        assert_eq!(l.words.len(), 4);
        assert!((l.start() - 1.0).abs() < 1e-9 && l.end() <= 2.3 + 1e-9);
    }

    #[test]
    fn step_and_nudge() {
        let mut p = project();
        let s = step_word(&p, Selection::word(0, 2), true);
        assert_eq!(s, Selection::word(1, 0));
        assert_eq!(step_word(&p, s, false), Selection::word(0, 2));
        assert!(nudge_word(&mut p, Selection::word(0, 1), 0.04));
        assert!((p.lines[0].words[1].start - 1.54).abs() < 1e-9);
        // Bloqué par le mot suivant (début 2.0, durée 0.3 → départ max 1.7).
        nudge_word(&mut p, Selection::word(0, 1), 5.0);
        assert!((p.lines[0].words[1].start - 1.7).abs() < 1e-9);
    }

    #[test]
    fn find_and_replace() {
        let mut p = project();
        assert_eq!(find_lines(&p, "DEUX", true), vec![0]);
        assert!(find_lines(&p, "DEUX", false).is_empty());
        // Même nombre de mots : timing conservé.
        assert_eq!(replace_all(&mut p, "Deux", "2", true), 1);
        assert_eq!(p.lines[0].text(), "un 2 trois");
        assert_eq!(p.lines[0].words[1].start, 1.5);
        // Un mot devient deux : répartition sur la réplique.
        replace_all(&mut p, "quatre", "quatre cinq", false);
        assert_eq!(p.lines[1].words.len(), 2);
    }

    #[test]
    fn sentence_typed_in_word_is_split() {
        let mut p = project();
        let s = set_word_text(&mut p, Selection::word(0, 1), "deux et demi");
        assert_eq!(s, Selection::word(0, 1));
        assert_eq!(p.lines[0].text(), "un deux et demi trois");
        let w = &p.lines[0].words;
        assert!((w[1].start - 1.5).abs() < 1e-9 && w[3].end <= 1.8 + 1e-9 && w[2].start > w[1].start);
    }

    #[test]
    fn line_timing_moves_and_stretches() {
        let mut p = project();
        // Déplacement : même durée.
        set_line_timing(&mut p, 0, 2.0, 3.3);
        assert!((p.lines[0].start() - 2.0).abs() < 1e-9 && (p.lines[0].end() - 3.3).abs() < 1e-9);
        // Étirement ×2.
        set_line_timing(&mut p, 0, 2.0, 4.6);
        let w = &p.lines[0].words;
        assert!((w[1].start - 3.0).abs() < 1e-9, "{}", w[1].start);
    }

    #[test]
    fn shift_range() {
        let mut p = project();
        shift(&mut p, 0.0, 5.0, 0.5);
        assert_eq!(p.lines[0].words[0].start, 1.5);
        assert_eq!(p.lines[1].words[0].start, 10.0);
    }
}
