//! Historique d'annulation par instantanés du projet.

use rythmo_core::Project;

pub struct History {
    undo: Vec<Project>,
    redo: Vec<Project>,
    max: usize,
}

impl History {
    pub fn new(max: usize) -> Self {
        History { undo: Vec::new(), redo: Vec::new(), max }
    }

    /// Mémorise l'état courant avant une modification.
    pub fn push(&mut self, current: &Project) {
        self.undo.push(current.clone());
        if self.undo.len() > self.max {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, current: &mut Project) -> bool {
        match self.undo.pop() {
            Some(p) => {
                self.redo.push(std::mem::replace(current, p));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, current: &mut Project) -> bool {
        match self.redo.pop() {
            Some(p) => {
                self.undo.push(std::mem::replace(current, p));
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo() {
        let mut h = History::new(2);
        let mut p = Project::default();
        h.push(&p);
        p.language = "fr".into();
        assert!(h.undo(&mut p));
        assert_eq!(p.language, "");
        assert!(h.redo(&mut p));
        assert_eq!(p.language, "fr");
        assert!(!h.redo(&mut p));
    }
}
