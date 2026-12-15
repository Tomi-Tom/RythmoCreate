//! Raccourcis clavier et dépôt de fichiers.

#[allow(unused_imports)]
use super::*;

impl RythmoApp {
    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.first() {
            self.open_path(p);
        }
        if ctx.egui_wants_keyboard_input() || self.analyze.open {
            return;
        }
        let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        let k = ctx.input(|i| Keys {
            space: i.key_pressed(Key::Space),
            left: i.key_pressed(Key::ArrowLeft),
            right: i.key_pressed(Key::ArrowRight),
            delete: i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
            undo: i.key_pressed(Key::Z),
            redo: i.key_pressed(Key::Y),
            save: i.key_pressed(Key::S),
            new_word: i.key_pressed(Key::N),
            mark_in: i.key_pressed(Key::I),
            mark_out: i.key_pressed(Key::O),
            tab: i.key_pressed(Key::Tab),
            digit: (0..9).find(|&d| i.key_pressed(keys[d])),
            shift: i.modifiers.shift,
            alt: i.modifiers.alt,
            cmd: i.modifiers.command,
        });
        let frame = 1.0 / self.fps().max(1.0);
        if k.space {
            self.player.stop_at = None;
            self.player.toggle();
        }
        if (k.left || k.right) && k.alt {
            // Alt + ← / → : décaler le mot sélectionné d'une image (Maj : 10 images).
            let d = if k.left { -frame } else { frame } * if k.shift { 10.0 } else { 1.0 };
            let before = self.project.clone();
            if rythmo_core::edit::nudge_word(&mut self.project, self.sel, d) {
                self.history.push(&before);
                self.dirty = true;
            }
        } else if k.left || k.right {
            // ← / → : une image ; Maj : une seconde.
            let step = if k.shift { 1.0 } else { frame };
            self.player.seek(self.player.time() + if k.left { -step } else { step });
        }
        if k.tab && self.mode == Mode::Edit {
            // Tab / Maj+Tab : mot suivant / précédent, la tête de lecture le suit.
            self.sel = rythmo_core::edit::step_word(&self.project, self.sel, !k.shift);
            if let (Some(l), Some(w)) = (self.sel.line, self.sel.word) {
                let t = self.project.lines[l].words[w].start;
                self.player.seek(t);
            }
        }
        if k.mark_in || k.mark_out {
            // I / O : début / fin de plage à la tête de lecture.
            let t = self.player.time();
            let (a, b) = self.timeline.range.unwrap_or((t, t));
            let (a, b) = if k.mark_in { (t, b.max(t)) } else { (a.min(t), t) };
            self.timeline.range = (b - a > 0.05).then_some((a, b)).or(Some((a, a + 0.05)));
        }
        if k.delete && self.mode == Mode::Edit {
            self.delete_selection();
        }
        if (k.cmd && k.undo && k.shift) || (k.cmd && k.redo) {
            self.redo();
        } else if k.cmd && k.undo {
            self.undo();
        }
        if k.cmd && k.save {
            self.save_project(false);
        }
        if k.new_word && !k.cmd && self.mode == Mode::Edit && self.player.path.is_some() {
            self.add_word_at_playhead();
        }
        if let (Some(d), false) = (k.digit, k.cmd) {
            if let Some(id) = self.project.speakers.get(d).map(|s| s.id) {
                self.assign_speaker_id(id);
            }
        }
    }
}

/// Touches lues à chaque image.
struct Keys {
    space: bool,
    left: bool,
    right: bool,
    delete: bool,
    undo: bool,
    redo: bool,
    save: bool,
    new_word: bool,
    mark_in: bool,
    mark_out: bool,
    tab: bool,
    digit: Option<usize>,
    shift: bool,
    alt: bool,
    cmd: bool,
}
