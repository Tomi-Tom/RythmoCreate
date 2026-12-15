//! Petits éléments d'interface réutilisables.

use egui::Ui;

/// Choix du nombre de locuteurs : automatique ou imposé.
pub(crate) fn speaker_count_combo(ui: &mut Ui, id: &str, value: &mut Option<usize>) {
    let label = |v: Option<usize>| v.map_or("Automatique".to_string(), |n| format!("{n} locuteurs"));
    egui::ComboBox::from_id_salt(id).width(140.0).selected_text(label(*value)).show_ui(ui, |ui| {
        ui.selectable_value(value, None, "Automatique");
        for n in 1..=12 {
            ui.selectable_value(value, Some(n), label(Some(n)));
        }
    });
}

pub(crate) fn human_secs(s: f32) -> String {
    let s = s.max(0.0) as u64;
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} min {:02} s", s / 60, s % 60),
        _ => format!("{} h {:02} min", s / 3600, (s % 3600) / 60),
    }
}

