//! Timeline éditable : règle, forme d'onde, plans, mots par piste (déplacer / étirer à la souris).

use crate::waveform::PEAKS_PER_SEC;
use crate::theme::{ACCENT, BG0, BG2, LINE, PLAYHEAD, TEXT2};
use egui::{Align2, Color32, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use rythmo_core::{Project, Rgba};

const RULER_H: f32 = 22.0;
const WAVE_H: f32 = 54.0;
const LANE_H: f32 = 46.0;
const EDGE_PX: f32 = 6.0;
const MIN_WORD: f64 = 0.03;

pub use rythmo_core::edit::Selection;

#[derive(Clone, Copy, PartialEq)]
enum DragKind {
    Move,
    /// Toute la réplique (attrapée entre ses mots).
    MoveLine,
    Start,
    End,
    Scrub,
    Range,
}

#[derive(Clone, Copy)]
struct Drag {
    kind: DragKind,
    line: usize,
    word: usize,
    orig: (f64, f64),
    grab_t: f64,
}

pub struct Timeline {
    pub view_start: f64,
    /// Zoom (pixels par seconde).
    pub zoom: f32,
    pub follow: bool,
    /// Extrait sélectionné (Maj + glisser sur la règle).
    pub range: Option<(f64, f64)>,
    /// Cadence de la vidéo (pour les timecodes).
    pub fps: f64,
    drag: Option<Drag>,
}

impl Default for Timeline {
    fn default() -> Self {
        Timeline { view_start: 0.0, zoom: 120.0, follow: true, range: None, fps: 25.0, drag: None }
    }
}

#[derive(Default)]
pub struct TimelineOut {
    pub seek: Option<f64>,
    /// Une modification commence (à empiler dans l'historique d'annulation).
    pub begin_edit: bool,
    pub changed: bool,
    /// Double-clic sur un mot : éditer son texte.
    pub edit_text: bool,
}

fn c32(c: Rgba, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.0, c.1, c.2, a)
}

fn nice_step(px_per_sec: f32) -> f64 {
    let min_px = 100.0;
    for s in [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0] {
        if s as f32 * px_per_sec >= min_px {
            return s;
        }
    }
    1200.0
}

/// Timecode HH:MM:SS:FF (images) au format des outils de montage.
/// Lit un timecode saisi : « HH:MM:SS:II », « MM:SS », « SS,ss » ou des secondes.
pub fn parse_tc(text: &str, fps: f64) -> Option<f64> {
    let t = text.trim().replace(',', ".");
    let parts: Vec<&str> = t.split(':').collect();
    let num = |s: &str| s.trim().parse::<f64>().ok();
    match parts.as_slice() {
        [s] => num(s),
        [m, s] => Some(num(m)? * 60.0 + num(s)?),
        [h, m, s] => Some(num(h)? * 3600.0 + num(m)? * 60.0 + num(s)?),
        [h, m, s, f] => Some(num(h)? * 3600.0 + num(m)? * 60.0 + num(s)? + num(f)? / fps.max(1.0)),
        _ => None,
    }
}

pub fn fmt_tc(t: f64, fps: f64) -> String {
    let fps = if fps > 1.0 { fps } else { 25.0 };
    let t = t.max(0.0);
    let total = (t * fps + 1e-6).floor() as u64;
    let nominal = fps.round() as u64;
    let secs = (t + 1e-9).floor() as u64;
    let ff = total.saturating_sub((secs as f64 * fps).floor() as u64).min(nominal - 1);
    format!("{:02}:{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60, ff)
}


impl Timeline {
    #[allow(clippy::too_many_arguments)]
    pub fn ui(&mut self, ui: &mut Ui, project: &mut Project, sel: &mut Selection, now: f64, duration: f64, playing: bool, peaks: &[u8]) -> TimelineOut {
        let mut out = TimelineOut::default();
        let lanes = rythmo_render::effective_lanes(project).max(1);
        let height = RULER_H + WAVE_H + lanes as f32 * LANE_H + 6.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let pps = self.zoom as f64;
        let duration = duration.max(project.lines.last().map_or(0.0, |l| l.end()) + 1.0);

        // Suivi de la tête de lecture.
        let view_len = rect.width() as f64 / pps;
        if playing && self.follow && (now < self.view_start || now > self.view_start + view_len * 0.85) {
            self.view_start = now - view_len * 0.15;
        }

        // Molette : Ctrl = zoom autour du curseur, sinon défilement horizontal.
        if resp.hovered() {
            let (zoom, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
            if (zoom - 1.0).abs() > 1e-3 {
                if let Some(p) = resp.hover_pos() {
                    let t_at = self.view_start + ((p.x - rect.left()) as f64) / pps;
                    self.zoom = (self.zoom * zoom).clamp(8.0, 2000.0);
                    self.view_start = t_at - ((p.x - rect.left()) as f64) / self.zoom as f64;
                }
            } else {
                let d = if scroll.x.abs() > scroll.y.abs() { scroll.x } else { scroll.y };
                if d != 0.0 {
                    self.view_start -= d as f64 / pps;
                    self.follow = false;
                }
            }
        }
        let pps = self.zoom as f64;
        let view_len = rect.width() as f64 / pps;
        self.view_start = self.view_start.clamp(-1.0, (duration - view_len * 0.5).max(-1.0));
        let x_of = |t: f64| rect.left() + ((t - self.view_start) * pps) as f32;
        let t_of = |x: f32| self.view_start + ((x - rect.left()) as f64) / pps;

        // Fond
        painter.rect_filled(rect, 4.0, BG0);
        painter.rect_stroke(rect, 4.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
        let ruler = Rect::from_min_size(rect.min, Vec2::new(rect.width(), RULER_H));
        let wave = Rect::from_min_size(Pos2::new(rect.left(), ruler.bottom()), Vec2::new(rect.width(), WAVE_H));
        let lanes_top = wave.bottom() + 3.0;
        painter.rect_filled(ruler, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, BG2);

        // Extrait sélectionné
        if let Some((a, b)) = self.range {
            let r = Rect::from_x_y_ranges(x_of(a)..=x_of(b), rect.y_range());
            painter.rect_filled(r, 0.0, ACCENT.gamma_multiply(0.09));
            painter.rect_filled(Rect::from_x_y_ranges(x_of(a)..=x_of(b), ruler.y_range()), 0.0, ACCENT.gamma_multiply(0.45));
        }

        // Règle
        let step = nice_step(self.zoom);
        let mut t = (self.view_start / step).floor() * step;
        while t < self.view_start + view_len {
            let x = x_of(t);
            painter.line_segment([Pos2::new(x, ruler.bottom() - 7.0), Pos2::new(x, ruler.bottom())], Stroke::new(1.0, TEXT2));
            painter.line_segment([Pos2::new(x, ruler.bottom()), Pos2::new(x, rect.bottom())], Stroke::new(1.0, Color32::from_white_alpha(10)));
            painter.text(Pos2::new(x + 4.0, ruler.top() + 4.0), Align2::LEFT_TOP, fmt_tc(t, self.fps), FontId::monospace(10.5), TEXT2);
            t += step;
        }

        // Forme d'onde
        if !peaks.is_empty() {
            let mid = wave.center().y;
            let col = TEXT2.gamma_multiply(0.75);
            let mut x = rect.left();
            while x < rect.right() {
                let t0 = t_of(x);
                let t1 = t_of(x + 1.0);
                let i0 = (t0 * PEAKS_PER_SEC).max(0.0) as usize;
                let i1 = ((t1 * PEAKS_PER_SEC).max(0.0) as usize).max(i0 + 1).min(peaks.len());
                if i0 < peaks.len() {
                    let m = peaks[i0..i1].iter().copied().max().unwrap_or(0) as f32 / 255.0;
                    let h = m * WAVE_H * 0.48;
                    painter.line_segment([Pos2::new(x, mid - h), Pos2::new(x, mid + h)], Stroke::new(1.0, col));
                }
                x += 1.0;
            }
        }

        // Plans
        for &c in &project.cuts {
            let x = x_of(c);
            if x >= rect.left() && x <= rect.right() {
                painter.line_segment([Pos2::new(x, ruler.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 60)));
            }
        }

        // Mots
        let lane_rect = |lane: u32| Rect::from_min_size(Pos2::new(rect.left(), lanes_top + lane as f32 * LANE_H), Vec2::new(rect.width(), LANE_H - 4.0));
        let mut hits: Vec<(Rect, usize, usize)> = Vec::new();
        let mut line_hits: Vec<(Rect, usize)> = Vec::new();
        for (li, line) in project.lines.iter().enumerate() {
            if line.end() < self.view_start - 1.0 || line.start() > self.view_start + view_len + 1.0 {
                continue;
            }
            let sp = project.speaker(line.speaker);
            let color = sp.map_or(Rgba::WHITE, |s| s.color);
            let lane = sp.map_or(0, |s| s.lane).min(lanes - 1);
            let lr = lane_rect(lane);
            let line_sel = sel.line == Some(li);
            let lr_line = Rect::from_x_y_ranges(x_of(line.start()) - 3.0..=x_of(line.end()) + 3.0, lr.y_range());
            line_hits.push((lr_line, li));
            painter.rect_filled(lr_line, 3.0, c32(color, if line_sel { 45 } else { 22 }));
            if line_sel {
                painter.rect_stroke(lr_line, 3.0, Stroke::new(1.0, c32(color, 160)), StrokeKind::Inside);
            }
            for (wi, w) in line.words.iter().enumerate() {
                let r = Rect::from_x_y_ranges(x_of(w.start)..=x_of(w.end).max(x_of(w.start) + 2.0), lr.top() + 6.0..=lr.bottom() - 6.0);
                if r.right() < rect.left() || r.left() > rect.right() {
                    continue;
                }
                let selected = line_sel && sel.word == Some(wi);
                painter.rect_filled(r, 2.0, c32(color, if selected { 235 } else { 140 }));
                if selected {
                    painter.rect_stroke(r, 2.0, Stroke::new(1.5, ACCENT), StrokeKind::Outside);
                }
                let clip = painter.with_clip_rect(r.shrink(2.0).intersect(rect));
                clip.text(Pos2::new(r.left() + 4.0, r.center().y), Align2::LEFT_CENTER, &w.text, FontId::proportional(12.5), Color32::from_rgb(16, 14, 20));
                hits.push((r, li, wi));
            }
        }

        // Tête de lecture
        let px = x_of(now);
        painter.line_segment([Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())], Stroke::new(1.5, PLAYHEAD));

        // --- Interaction ---
        let hover = resp.hover_pos();
        let hit_at = |p: Pos2| -> Option<(DragKind, usize, usize)> {
            hits.iter().rev().find(|(r, ..)| r.expand2(Vec2::new(EDGE_PX * 0.5, 0.0)).contains(p)).map(|&(r, li, wi)| {
                let kind = if (p.x - r.left()).abs() <= EDGE_PX && r.width() > EDGE_PX * 2.0 {
                    DragKind::Start
                } else if (p.x - r.right()).abs() <= EDGE_PX {
                    DragKind::End
                } else {
                    DragKind::Move
                };
                (kind, li, wi)
            })
        };
        if let Some(p) = hover {
            match hit_at(p).map(|h| h.0) {
                Some(DragKind::Start) | Some(DragKind::End) => ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal),
                Some(DragKind::Move) => ui.ctx().set_cursor_icon(CursorIcon::Grab),
                _ if line_hits.iter().any(|(r, _)| r.contains(p)) => ui.ctx().set_cursor_icon(CursorIcon::Move),
                _ => {}
            }
        }

        if resp.drag_started() {
            if let Some(p) = resp.interact_pointer_pos() {
                let shift = ui.input(|i| i.modifiers.shift);
                self.drag = if ruler.contains(p) && shift {
                    let t = t_of(p.x);
                    self.range = Some((t, t));
                    Some(Drag { kind: DragKind::Range, line: 0, word: 0, orig: (t, t), grab_t: t })
                } else if let Some((kind, li, wi)) = hit_at(p) {
                    let w = &project.lines[li].words[wi];
                    *sel = Selection { line: Some(li), word: Some(wi) };
                    out.begin_edit = true;
                    Some(Drag { kind, line: li, word: wi, orig: (w.start, w.end), grab_t: t_of(p.x) })
                } else if let Some(&(_, li)) = line_hits.iter().rev().find(|(r, _)| r.contains(p)) {
                    // Entre les mots : on déplace toute la réplique.
                    let l = &project.lines[li];
                    *sel = Selection { line: Some(li), word: None };
                    out.begin_edit = true;
                    Some(Drag { kind: DragKind::MoveLine, line: li, word: 0, orig: (l.start(), l.end()), grab_t: t_of(p.x) })
                } else {
                    out.seek = Some(t_of(p.x).max(0.0));
                    Some(Drag { kind: DragKind::Scrub, line: 0, word: 0, orig: (0.0, 0.0), grab_t: 0.0 })
                };
            }
        }
        if let (Some(d), Some(p)) = (self.drag, resp.interact_pointer_pos()) {
            if resp.dragged() {
                let t = t_of(p.x);
                match d.kind {
                    DragKind::Scrub => out.seek = Some(t.max(0.0)),
                    DragKind::Range => self.range = Some((d.grab_t.min(t).max(0.0), d.grab_t.max(t))),
                    DragKind::MoveLine => {
                        // Décalage direct (sans retri pendant le glissement : l'index reste valable).
                        let target = (d.orig.0 + (t - d.grab_t)).max(0.0);
                        let line = &mut project.lines[d.line];
                        let delta = target - line.start();
                        if delta.abs() > 1e-9 {
                            for w in &mut line.words {
                                w.start += delta;
                                w.end += delta;
                            }
                            out.changed = true;
                        }
                    }
                    _ => {
                        let line = &project.lines[d.line];
                        let prev_end = if d.word > 0 { line.words[d.word - 1].end } else { f64::NEG_INFINITY };
                        let next_start = line.words.get(d.word + 1).map_or(f64::INFINITY, |w| w.start);
                        let dt = t - d.grab_t;
                        let (mut s, mut e) = d.orig;
                        match d.kind {
                            DragKind::Move => {
                                let len = e - s;
                                s = (s + dt).max(prev_end).max(0.0);
                                e = s + len;
                                if e > next_start {
                                    e = next_start;
                                    s = e - len;
                                }
                            }
                            DragKind::Start => s = (s + dt).clamp(prev_end.max(0.0), e - MIN_WORD),
                            DragKind::End => e = (e + dt).clamp(s + MIN_WORD, next_start),
                            _ => {}
                        }
                        let w = &mut project.lines[d.line].words[d.word];
                        if (w.start, w.end) != (s, e) {
                            w.start = s;
                            w.end = e;
                            out.changed = true;
                        }
                    }
                }
            }
        }
        if resp.drag_stopped() {
            if let Some(Drag { kind: DragKind::MoveLine, line, .. }) = self.drag {
                // Fin du déplacement : remise en ordre et réplique toujours sélectionnée.
                let start = project.lines[line].start();
                project.normalize();
                sel.line = project.lines.iter().position(|l| (l.start() - start).abs() < 1e-9);
                sel.word = None;
            }
            if let Some(Drag { kind: DragKind::Range, .. }) = self.drag {
                if let Some((a, b)) = self.range {
                    if b - a < 0.1 {
                        self.range = None;
                    }
                }
            }
            self.drag = None;
        }
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if let Some((_, li, wi)) = hit_at(p) {
                    *sel = Selection { line: Some(li), word: Some(wi) };
                } else if !ruler.contains(p) {
                    *sel = Selection::default();
                    out.seek = Some(t_of(p.x).max(0.0));
                } else {
                    out.seek = Some(t_of(p.x).max(0.0));
                }
            }
        }
        if resp.double_clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if let Some((_, li, wi)) = hit_at(p) {
                    *sel = Selection { line: Some(li), word: Some(wi) };
                    out.edit_text = true;
                }
            }
        }
        out
    }
}
