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
        let (space, left, right, del, z, y, s, n, digit, shift, cmd) = ctx.input(|i| {
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::Z),
                i.key_pressed(Key::Y),
                i.key_pressed(Key::S),
                i.key_pressed(Key::N),
                (0..9).find(|&d| i.key_pressed(keys[d])),
                i.modifiers.shift,
                i.modifiers.command,
            )
        });
        if space {
            self.player.stop_at = None;
            self.player.toggle();
        }
        // ← / → : une image ; Maj : une seconde.
        let step = if shift { 1.0 } else { 1.0 / self.fps().max(1.0) };
        if left {
            self.player.seek(self.player.time() - step);
        }
        if right {
            self.player.seek(self.player.time() + step);
        }
        if del && self.mode == Mode::Edit {
            self.delete_selection();
        }
        if (cmd && z && shift) || (cmd && y) {
            self.redo();
        } else if cmd && z {
            self.undo();
        }
        if cmd && s {
            self.save_project(false);
        }
        if n && !cmd && self.mode == Mode::Edit && self.player.path.is_some() {
            self.add_word_at_playhead();
        }
        if let (Some(d), false) = (digit, cmd) {
            if let Some(id) = self.project.speakers.get(d).map(|s| s.id) {
                self.assign_speaker_id(id);
            }
        }
    }
}
