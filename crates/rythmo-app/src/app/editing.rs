//! Commandes d'édition : chaque commande mémorise l'état (annulation) puis délègue à
//! `rythmo_core::edit`, qui porte la logique (testée indépendamment de l'interface).

#[allow(unused_imports)]
use super::*;
use rythmo_core::edit;

impl RythmoApp {
    pub(crate) fn add_word_at_playhead(&mut self) {
        self.snapshot();
        self.ensure_speaker();
        let speaker = self.sel.line.and_then(|l| self.project.lines.get(l)).map(|l| l.speaker).unwrap_or(self.project.speakers[0].id);
        self.sel = edit::add_word(&mut self.project, self.sel, self.player.time(), "mot", speaker);
        self.focus_word_text = true;
    }

    pub(crate) fn delete_selection(&mut self) {
        if self.sel.line.is_none() {
            return;
        }
        self.snapshot();
        self.sel = edit::delete(&mut self.project, self.sel);
    }

    pub(crate) fn split_line(&mut self) {
        self.snapshot();
        self.sel = edit::split_line(&mut self.project, self.sel);
    }

    pub(crate) fn merge_with_previous(&mut self) {
        self.snapshot();
        self.sel = edit::merge_with_previous(&mut self.project, self.sel);
    }

    pub(crate) fn assign_speaker_id(&mut self, id: u32) {
        let before = self.project.clone();
        if edit::set_speaker(&mut self.project, self.sel, id) {
            self.history.push(&before);
            self.dirty = true;
        }
    }

    /// Remplace le texte d'une réplique ; si le nombre de mots change, la réplique est recalée
    /// sur la voix automatiquement (sinon les mots seraient répartis uniformément).
    pub(crate) fn apply_line_text(&mut self, li: usize, text: &str) {
        self.snapshot();
        if edit::set_line_text(&mut self.project, li, text) {
            self.sel.word = None;
            self.realign_line_or_hint(li);
        }
    }

    /// Remplace le texte du mot sélectionné ; plusieurs mots saisis = découpage + recalage.
    pub(crate) fn apply_word_text(&mut self, text: &str) {
        let Some(li) = self.sel.line else { return };
        let before = self.project.lines.get(li).map(|l| l.words.len()).unwrap_or(0);
        self.snapshot();
        self.sel = edit::set_word_text(&mut self.project, self.sel, text);
        if self.project.lines.get(li).map(|l| l.words.len()).unwrap_or(0) > before {
            self.realign_line_or_hint(li);
        }
    }

    /// Recale une réplique si c'est possible maintenant, sinon explique comment le faire.
    fn realign_line_or_hint(&mut self, li: usize) {
        let Some(l) = self.project.lines.get(li) else { return };
        let (a, b) = (l.start(), l.end());
        let lang = self.project_language();
        if self.player.path.is_some() && !self.busy() && rythmo_engine::stages::align::supports(&lang) {
            self.start_realign_range(a, b);
        } else {
            self.info("Mots répartis sur la réplique : utilisez « Recaler » pour les caler sur la voix.");
        }
    }

    /// Change l'entrée et la sortie d'une réplique (les mots suivent proportionnellement).
    pub(crate) fn apply_line_timing(&mut self, li: usize, start: f64, end: f64, snapshot: bool) {
        if snapshot {
            self.snapshot();
        }
        self.dirty = true;
        edit::set_line_timing(&mut self.project, li, start, end);
        // L'ordre des répliques peut changer : on resélectionne la même réplique.
        if let Some(i) = self.project.lines.iter().position(|l| (l.start() - start.max(0.0)).abs() < 1e-6) {
            self.sel = Selection { line: Some(i), word: None };
        }
    }

    pub(crate) fn remove_speaker(&mut self, index: usize) {
        self.snapshot();
        edit::remove_speaker(&mut self.project, index);
    }
}
