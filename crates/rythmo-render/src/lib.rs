//! Rendu de la bande rythmo : fonction pure `render(project, t) -> image`.
//! Garantit que l'aperçu et l'export produisent exactement la même image.

use ab_glyph::{Font, FontRef, GlyphId, OutlineCurve};
use rythmo_core::{BandFont, Project, Rgba, Seconds, Style};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap, Point,
    Rect, Shader, SpreadMode, Stroke, Transform,
};

static FONT_ROUNDED: &[u8] = include_bytes!("../../../assets/fonts/LilitaOne-Regular.ttf");
static FONT_STRAIGHT: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexSans-SemiBold.ttf");

/// Largeur de référence pour laquelle `pixels_per_second` est exprimé.
pub const REFERENCE_WIDTH: f32 = 1920.0;
/// Étirement horizontal maximal des lettres avant d'espacer les lettres.
const MAX_STRETCH: f32 = 1.8;
/// Compression horizontale absolue (cas extrêmes : le mot déborde alors un peu).
const MIN_STRETCH: f32 = 0.35;
/// Interlettrage maximal ajouté quand un mot dispose de beaucoup de place (fraction de la taille).
const MAX_LETTER_SPACING: f32 = 0.12;
/// Réduction de taille maximale d'un mot trop rapide (en gardant ses proportions).
const MIN_SIZE_SCALE: f32 = 0.5;

/// Ajustement d'un mot dans sa durée : (facteur de taille uniforme, étirement horizontal).
/// `fit` = largeur disponible / largeur naturelle. Les lettres ne sont jamais écrasées sous
/// `min_squash` : le mot rapetisse d'abord (jusqu'à `MIN_SIZE_SCALE`).
pub fn fit_word(fit: f32, min_squash: f32) -> (f32, f32) {
    let min_squash = min_squash.clamp(0.3, 1.0);
    if fit >= min_squash {
        return (1.0, fit.min(MAX_STRETCH));
    }
    let scale = (fit / min_squash).max(MIN_SIZE_SCALE);
    (scale, (fit / scale).max(MIN_STRETCH))
}

pub struct Renderer {
    rounded: FontRef<'static>,
    straight: FontRef<'static>,
    /// Police utilisée pour le rendu en cours (choisie d'après le style).
    font: FontRef<'static>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

fn color(c: Rgba) -> Color {
    Color::from_rgba8(c.0, c.1, c.2, c.3)
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(c));
    p.anti_alias = true;
    p
}

fn luminance(c: Rgba) -> f32 {
    (0.2126 * c.0 as f32 + 0.7152 * c.1 as f32 + 0.0722 * c.2 as f32) / 255.0
}

fn lighten(c: Rgba, k: f32) -> Rgba {
    let f = |v: u8| (v as f32 + (255.0 - v as f32) * k) as u8;
    Rgba(f(c.0), f(c.1), f(c.2), c.3)
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Nombre de pistes réellement utilisées (≤ `style.lanes`).
pub fn effective_lanes(project: &Project) -> u32 {
    let max = project.style.lanes.max(1);
    project.speakers.iter().map(|s| s.lane.min(max - 1) + 1).max().unwrap_or(1)
}

/// Silence maximal entre deux mots absorbé par l'écriture du premier (s).
const JOIN_GAP_S: f64 = 0.35;

/// Fin visuelle d'un mot : il s'étale jusqu'au mot suivant si le silence entre eux est court,
/// comme sur une bande rythmo écrite à la main.
pub fn visual_end(words: &[rythmo_core::Word], i: usize) -> Seconds {
    let w = &words[i];
    match words.get(i + 1) {
        Some(n) if n.start - w.end <= JOIN_GAP_S && n.start > w.end => n.start,
        _ => w.end,
    }
}

/// Taille du texte des mots (px) : plafonnée selon la vitesse pour qu'à débit normal
/// (~13 lettres/s) les mots gardent des proportions lisibles.
pub fn word_size(style: &Style, g: &BandGeometry) -> f32 {
    let pill_h = g.lane_h * 0.70;
    ((pill_h * 0.74).min(g.px_per_sec * 0.14).max(pill_h * 0.3) * style.text_scale.clamp(0.4, 2.0)).min(pill_h * 0.95)
}

/// Géométrie calculée pour une taille de bande donnée.
pub struct BandGeometry {
    pub width: f32,
    pub height: f32,
    pub px_per_sec: f32,
    pub sync_x: f32,
    pub lane_top: f32,
    pub lane_h: f32,
}

impl BandGeometry {
    pub fn new(style: &Style, lanes: u32, width: u32, height: u32) -> Self {
        let width = width as f32;
        let height = height as f32;
        let scale = width / REFERENCE_WIDTH;
        let margin = height * 0.06;
        let lanes = lanes.max(1) as f32;
        BandGeometry {
            width,
            height,
            px_per_sec: style.pixels_per_second * scale,
            sync_x: width * style.sync_position.clamp(0.0, 1.0),
            lane_top: margin,
            lane_h: (height - 2.0 * margin) / lanes,
        }
    }

    /// Abscisse à l'écran de l'instant `time` quand la tête de lecture est à `t`.
    pub fn x_of(&self, time: Seconds, t: Seconds) -> f32 {
        self.sync_x + ((time - t) as f32) * self.px_per_sec
    }

    /// Fenêtre de temps visible.
    pub fn visible(&self, t: Seconds) -> (Seconds, Seconds) {
        let before = (self.sync_x / self.px_per_sec) as f64;
        let after = ((self.width - self.sync_x) / self.px_per_sec) as f64;
        (t - before - 1.0, t + after + 1.0)
    }
}

impl Renderer {
    pub fn new() -> Self {
        let rounded = FontRef::try_from_slice(FONT_ROUNDED).expect("police intégrée valide");
        let straight = FontRef::try_from_slice(FONT_STRAIGHT).expect("police intégrée valide");
        Renderer { rounded: rounded.clone(), straight, font: rounded }
    }

    /// Taille de la bande (en pixels) pour une vidéo `w`×`h`. Hauteur paire (requis par les encodeurs).
    pub fn band_size(style: &Style, video_w: u32, video_h: u32) -> (u32, u32) {
        let h = ((video_h as f32 * style.height_ratio).round() as u32).max(16);
        (video_w, h + h % 2)
    }

    /// Dessine la bande à l'instant `t` dans `pm` (efface le contenu précédent).
    pub fn render(&self, project: &Project, t: Seconds, pm: &mut Pixmap) {
        let font = match project.style.font {
            BandFont::Rounded => self.rounded.clone(),
            BandFont::Straight => self.straight.clone(),
        };
        let r = Renderer { rounded: self.rounded.clone(), straight: self.straight.clone(), font };
        r.render_with_font(project, t, pm);
    }

    fn render_with_font(&self, project: &Project, t: Seconds, pm: &mut Pixmap) {
        let style = &project.style;
        let lanes = effective_lanes(project);
        let g = BandGeometry::new(style, lanes, pm.width(), pm.height());
        let scale = g.width / REFERENCE_WIDTH;
        pm.fill(Color::TRANSPARENT);

        self.draw_background(style, lanes, &g, pm);
        // Couleur des repères (barre, plans) : sombre sur fond clair, blanche sinon.
        let fg = if luminance(style.background) > 0.6 { Rgba(24, 20, 30, 255) } else { Rgba::WHITE };
        let (vis_a, vis_b) = g.visible(t);

        // Plans (cuts)
        if style.show_cuts {
            let mut p = paint(fg.with_alpha(70));
            p.anti_alias = false;
            for &c in project.cuts.iter().filter(|&&c| c >= vis_a && c <= vis_b) {
                let x = g.x_of(c, t);
                if let Some(r) = Rect::from_xywh(x - scale, 0.0, (2.0 * scale).max(1.0), g.height) {
                    pm.fill_rect(r, &p, Transform::identity(), None);
                }
                let mut pb = PathBuilder::new();
                let s = 9.0 * scale;
                pb.move_to(x - s, 0.0);
                pb.line_to(x + s, 0.0);
                pb.line_to(x, s * 1.3);
                pb.close();
                if let Some(path) = pb.finish() {
                    pm.fill_path(&path, &paint(fg.with_alpha(160)), FillRule::Winding, Transform::identity(), None);
                }
            }
        }

        // Masque « déjà prononcé » : tout ce qui est à gauche de la barre de synchro.
        let mut said = Mask::new(pm.width(), pm.height()).expect("mask");
        if let Some(r) = Rect::from_xywh(0.0, 0.0, g.sync_x, g.height) {
            said.fill_path(&PathBuilder::from_rect(r), FillRule::Winding, false, Transform::identity());
        }

        let mut active_color: Option<Rgba> = None;
        for (i, line) in project.lines.iter().enumerate() {
            if line.end() < vis_a || line.start() > vis_b {
                continue;
            }
            let Some(sp) = project.speaker(line.speaker) else { continue };
            let lane = sp.lane.min(lanes - 1) as f32;
            let lane_y = g.lane_top + lane * g.lane_h;
            let pill_y = lane_y + g.lane_h * 0.24;
            let pill_h = g.lane_h * 0.70;
            let pad = 10.0 * scale;
            let x0 = g.x_of(line.start(), t) - pad;
            let x1 = g.x_of(line.end(), t) + pad;
            let speaking = t >= line.start() && t < line.end();
            if speaking {
                active_color = Some(sp.color);
            }

            // Pastille de la réplique
            if let Some(path) = rounded_rect(x0, pill_y, x1 - x0, pill_h, pill_h * 0.3) {
                let fill_a = if speaking { 90 } else { 55 };
                pm.fill_path(&path, &paint(sp.color.with_alpha(fill_a)), FillRule::Winding, Transform::identity(), None);
                let stroke = Stroke { width: (if speaking { 3.0 } else { 2.0 }) * scale.max(0.5), ..Stroke::default() };
                pm.stroke_path(&path, &paint(sp.color.with_alpha(220)), &stroke, Transform::identity(), None);
            }

            // Nom du personnage
            if style.show_names {
                let size = g.lane_h * 0.19;
                self.draw_text(pm, &sp.name, x0 + pad * 0.5, lane_y + g.lane_h * 0.21, size, 1.0, 1.0, 0.0, sp.color, style.outline, None, None);
            }

            // Bips de décompte avant la réplique (si la piste est libre)
            if style.show_countdown {
                let prev_end = project.lines[..i]
                    .iter()
                    .filter(|l| project.speaker(l.speaker).map(|s| s.lane) == Some(sp.lane))
                    .map(|l| l.end())
                    .fold(f64::NEG_INFINITY, f64::max);
                if line.start() - prev_end > 1.6 {
                    let cy = pill_y + pill_h * 0.5;
                    for k in 1..=3 {
                        let bt = line.start() - 0.5 * k as f64;
                        let x = g.x_of(bt, t);
                        let r = (4.0 + (4 - k) as f32 * 2.0) * scale.max(0.5);
                        let passed = bt <= t;
                        let c = if passed { sp.color } else { sp.color.with_alpha(130) };
                        if let Some(circle) = PathBuilder::from_circle(x, cy, r) {
                            pm.fill_path(&circle, &paint(c), FillRule::Winding, Transform::identity(), None);
                        }
                    }
                }
            }

            // Mots
            let size = word_size(style, &g);
            let cy = pill_y + pill_h * 0.5;
            for (wi, w) in line.words.iter().enumerate() {
                if w.end < vis_a || w.start > vis_b {
                    continue;
                }
                // Le mot s'étale jusqu'au suivant (court silence inclus), avec un petit espace.
                let span = visual_end(&line.words, wi) - w.start;
                // Espace entre mots proportionnel à la taille du texte (≈ une espace typographique).
                let gap = (size * 0.28).max(6.0 * scale).min(span as f32 * g.px_per_sec * 0.3);
                let wx0 = g.x_of(w.start, t) + gap / 2.0;
                let width = (span as f32 * g.px_per_sec - gap).max(1.0);
                let active = t >= w.start && t < w.end;
                let sy = if active && style.pulse {
                    let p = ((t - w.start) / w.duration().max(1e-3)) as f32;
                    1.0 + 0.16 * (std::f32::consts::PI * p).sin()
                } else {
                    1.0
                };
                // Sur fond clair, la couleur du perso est gardée pure (plus lisible).
                let said_color = if luminance(style.background) > 0.6 { sp.color } else { lighten(sp.color, 0.25) };
                // Texte blanc (à venir) puis recouvert de la couleur du perso à gauche de la barre.
                let outline = style.outline;
                self.draw_fitted(pm, &w.text, wx0, width, cy, size, sy, style.text_color, outline, style.min_squash, None);
                self.draw_fitted(pm, &w.text, wx0, width, cy, size, sy, said_color, outline, style.min_squash, Some(&said));
            }
        }

        self.draw_sync_bar(&g, scale, active_color, fg, pm);
    }

    fn draw_background(&self, style: &Style, lanes: u32, g: &BandGeometry, pm: &mut Pixmap) {
        let bg = style.background;
        let top = lighten(bg, 0.12);
        let shader = LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(0.0, g.height),
            vec![GradientStop::new(0.0, color(top)), GradientStop::new(1.0, color(bg))],
            SpreadMode::Pad,
            Transform::identity(),
        );
        let mut p = Paint::default();
        p.shader = shader.unwrap_or(Shader::SolidColor(color(bg)));
        if let Some(r) = Rect::from_xywh(0.0, 0.0, g.width, g.height) {
            pm.fill_rect(r, &p, Transform::identity(), None);
        }
        // Séparateurs de pistes
        let sep = if luminance(bg) > 0.6 { Rgba(0, 0, 0, 22) } else { Rgba(255, 255, 255, 18) };
        let p = paint(sep);
        for i in 1..lanes {
            let y = g.lane_top + i as f32 * g.lane_h;
            if let Some(r) = Rect::from_xywh(0.0, y - 0.5, g.width, 1.0) {
                pm.fill_rect(r, &p, Transform::identity(), None);
            }
        }
    }

    fn draw_sync_bar(&self, g: &BandGeometry, scale: f32, active: Option<Rgba>, fg: Rgba, pm: &mut Pixmap) {
        let glow = active.unwrap_or(fg);
        let x = g.sync_x;
        for (w, a) in [(26.0, 22u8), (14.0, 45), (7.0, 90)] {
            let w = w * scale.max(0.5) * if active.is_some() { 1.0 } else { 0.6 };
            if let Some(r) = Rect::from_xywh(x - w / 2.0, 0.0, w, g.height) {
                pm.fill_rect(r, &paint(glow.with_alpha(a)), Transform::identity(), None);
            }
        }
        let core = 3.0 * scale.max(0.6);
        if let Some(r) = Rect::from_xywh(x - core / 2.0, 0.0, core, g.height) {
            pm.fill_rect(r, &paint(fg), Transform::identity(), None);
        }
        // Flèches haut et bas
        let s = 12.0 * scale.max(0.5);
        for (y0, dir) in [(0.0, 1.0), (g.height, -1.0)] {
            let mut pb = PathBuilder::new();
            pb.move_to(x - s, y0);
            pb.line_to(x + s, y0);
            pb.line_to(x, y0 + dir * s * 1.2);
            pb.close();
            if let Some(path) = pb.finish() {
                pm.fill_path(&path, &paint(fg), FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    /// Glyphes + position (unités police) + largeur totale (unités police).
    fn layout(&self, text: &str) -> (Vec<(GlyphId, f32)>, f32) {
        let mut out = Vec::with_capacity(text.len());
        let mut pen = 0.0;
        let mut prev: Option<GlyphId> = None;
        for ch in text.chars() {
            let id = self.font.glyph_id(ch);
            if let Some(p) = prev {
                pen += self.font.kern_unscaled(p, id);
            }
            out.push((id, pen));
            pen += self.font.h_advance_unscaled(id);
            prev = Some(id);
        }
        (out, pen)
    }

    fn with_font(&self, font: BandFont) -> Renderer {
        let f = match font {
            BandFont::Rounded => self.rounded.clone(),
            BandFont::Straight => self.straight.clone(),
        };
        Renderer { rounded: self.rounded.clone(), straight: self.straight.clone(), font: f }
    }

    /// Part des mots (0–1) qui ne tiennent pas dans leur durée sans rapetisser, avec ce style.
    pub fn squash_ratio(&self, project: &Project, style: &Style) -> f32 {
        let r = self.with_font(style.font);
        let (w, h) = Self::band_size(style, 1920, 1080);
        let g = BandGeometry::new(style, effective_lanes(project), w, h);
        let size = word_size(style, &g);
        let (mut tight, mut total) = (0usize, 0usize);
        for (line, wi) in project.lines.iter().flat_map(|l| (0..l.words.len()).map(move |i| (l, i))) {
            let w = &line.words[wi];
            let natural = r.measure(&w.text, size);
            if natural <= 0.0 {
                continue;
            }
            total += 1;
            let width = (visual_end(&line.words, wi) - w.start) as f32 * g.px_per_sec - 6.0;
            if width / natural < style.min_squash {
                tight += 1;
            }
        }
        if total == 0 { 0.0 } else { tight as f32 / total as f32 }
    }

    /// Plus petite vitesse (px/s, ≤ 1000) pour laquelle au plus `target` des mots doivent rapetisser.
    pub fn suggest_speed(&self, project: &Project, target: f32) -> f32 {
        let mut style = project.style.clone();
        let mut pps = 150.0;
        while pps < 1000.0 {
            style.pixels_per_second = pps;
            if self.squash_ratio(project, &style) <= target {
                return pps;
            }
            pps += 25.0;
        }
        1000.0
    }

    /// Mesure la largeur naturelle d'un texte à la taille `size` (px).
    pub fn measure(&self, text: &str, size: f32) -> f32 {
        let k = size / self.font.units_per_em().unwrap_or(1000.0);
        self.layout(text).1 * k
    }

    /// Dessine `text` étiré pour occuper exactement `[x, x + width]`, centré verticalement sur `cy`.
    #[allow(clippy::too_many_arguments)]
    fn draw_fitted(&self, pm: &mut Pixmap, text: &str, x: f32, width: f32, cy: f32, size: f32, sy: f32, c: Rgba, outline: bool, min_squash: f32, mask: Option<&Mask>) {
        let natural = self.measure(text, size);
        if natural <= 0.0 {
            return;
        }
        let (scale, stretch) = fit_word(width / natural, min_squash);
        let size = size * scale;
        let natural = natural * scale;
        let n = text.chars().count();
        let extra = (width - natural * stretch).max(0.0);
        // Interlettrage plafonné (lisibilité) : au-delà, la place restante reste vide après le mot.
        let max_spacing = size * MAX_LETTER_SPACING;
        let (spacing, x) = if n > 1 {
            ((extra / (n - 1) as f32).min(max_spacing), x)
        } else {
            (0.0, x)
        };
        let k = size / self.font.units_per_em().unwrap_or(1000.0);
        let asc = self.font.ascent_unscaled();
        let desc = self.font.descent_unscaled();
        let baseline = cy + (asc + desc) * 0.5 * k * 0.8;
        self.draw_text(pm, text, x, baseline, size, stretch, sy, spacing, c, outline, Some(cy), mask);
    }

    /// Dessine un texte avec contour sombre. `sx`/`sy` étirent les glyphes ; `spacing` ajoute des px entre lettres.
    /// Si `pivot_y` est fourni, l'étirement vertical se fait autour de cette ordonnée.
    #[allow(clippy::too_many_arguments)]
    fn draw_text(&self, pm: &mut Pixmap, text: &str, x: f32, baseline: f32, size: f32, sx: f32, sy: f32, spacing: f32, c: Rgba, outline: bool, pivot_y: Option<f32>, mask: Option<&Mask>) {
        let k = size / self.font.units_per_em().unwrap_or(1000.0);
        let (glyphs, _) = self.layout(text);
        let pivot = pivot_y.unwrap_or(baseline);
        let base = pivot + (baseline - pivot) * sy;
        let mut pb = PathBuilder::new();
        for (i, (id, pen)) in glyphs.iter().enumerate() {
            let gx = x + pen * k * sx + i as f32 * spacing;
            self.append_glyph(&mut pb, *id, Transform::from_row(k * sx, 0.0, 0.0, -k * sy, gx, base));
        }
        let Some(path) = pb.finish() else { return };
        if outline {
            let st = Stroke { width: (size * 0.12).max(1.0), line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
            pm.stroke_path(&path, &paint(Rgba(10, 8, 20, 230)), &st, Transform::identity(), mask);
        }
        pm.fill_path(&path, &paint(c), FillRule::Winding, Transform::identity(), mask);
    }

    fn append_glyph(&self, pb: &mut PathBuilder, id: GlyphId, ts: Transform) {
        let Some(outline) = self.font.outline(id) else { return };
        let map = |p: ab_glyph::Point| {
            let mut pt = Point::from_xy(p.x, p.y);
            ts.map_point(&mut pt);
            pt
        };
        let mut last: Option<Point> = None;
        for curve in &outline.curves {
            let (start, end) = match curve {
                OutlineCurve::Line(a, b) => (map(*a), map(*b)),
                OutlineCurve::Quad(a, _, c) => (map(*a), map(*c)),
                OutlineCurve::Cubic(a, _, _, d) => (map(*a), map(*d)),
            };
            if last.map_or(true, |l| (l.x - start.x).abs() > 1e-3 || (l.y - start.y).abs() > 1e-3) {
                if last.is_some() {
                    pb.close();
                }
                pb.move_to(start.x, start.y);
            }
            match curve {
                OutlineCurve::Line(_, _) => pb.line_to(end.x, end.y),
                OutlineCurve::Quad(_, b, _) => {
                    let b = map(*b);
                    pb.quad_to(b.x, b.y, end.x, end.y)
                }
                OutlineCurve::Cubic(_, b, c, _) => {
                    let (b, c) = (map(*b), map(*c));
                    pb.cubic_to(b.x, b.y, c.x, c.y, end.x, end.y)
                }
            }
            last = Some(end);
        }
        if last.is_some() {
            pb.close();
        }
    }
}

/// Convertit un pixmap (alpha prémultiplié) en RGBA « droit » attendu par ffmpeg.
pub fn to_straight_rgba(pm: &Pixmap, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(pm.data().len());
    for px in pm.pixels() {
        let c = px.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rythmo_core::{Line, Word};

    fn demo() -> Project {
        let mut p = Project::default();
        let a = p.add_speaker("Alice");
        p.lines.push(Line {
            speaker: a,
            words: vec![
                Word { text: "Bonjour".into(), start: 1.0, end: 1.6 },
                Word { text: "toi".into(), start: 1.7, end: 2.4 },
            ],
        });
        p
    }

    #[test]
    fn words_never_squashed_below_limit() {
        // Assez de place : étirement simple.
        assert_eq!(fit_word(1.2, 0.72), (1.0, 1.2));
        // Un peu serré : on écrase jusqu'à la limite.
        assert_eq!(fit_word(0.8, 0.72), (1.0, 0.8));
        // Trop serré : le mot rapetisse, l'écrasement reste à la limite.
        let (scale, sx) = fit_word(0.5, 0.72);
        assert!((scale - 0.5 / 0.72).abs() < 1e-6 && (sx - 0.72).abs() < 1e-6);
        // Extrême : taille minimale atteinte, déborde.
        let (scale, sx) = fit_word(0.1, 0.72);
        assert_eq!(scale, MIN_SIZE_SCALE);
        assert!(sx < 0.72);
    }

    #[test]
    fn word_at_sync_bar_when_spoken() {
        let p = demo();
        let g = BandGeometry::new(&p.style, 2, 1920, 300);
        assert!((g.x_of(1.0, 1.0) - g.sync_x).abs() < 1e-4);
    }

    #[test]
    fn renders_nonempty() {
        let p = demo();
        let r = Renderer::new();
        let mut pm = Pixmap::new(1920, 300).unwrap();
        r.render(&p, 1.2, &mut pm);
        assert!(pm.pixels().iter().any(|px| px.alpha() > 0));
    }
}
