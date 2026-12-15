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

    pub(crate) fn remove_speaker(&mut self, index: usize) {
        self.snapshot();
        edit::remove_speaker(&mut self.project, index);
    }
}
