//! Mapping de projection (V3) : la composition vidéo est dessinée dans une image de travail, le
//! **canvas**, puis des zones du canvas sont envoyées vers des **surfaces** déformées sur une ou
//! plusieurs **sorties** (vidéoprojecteurs, écrans LED, murs de télés).
//!
//! Coordonnées normalisées : (0, 0) en haut à gauche, (1, 1) en bas à droite, dans le canvas
//! pour les zones sources, dans l'image de la sortie pour les déformations et les masques.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    /// résolution du canvas (largeur, hauteur)
    #[serde(default = "default_canvas")]
    pub canvas: [u32; 2],
    /// sorties ; vide : une sortie (choisie au lancement du moteur) qui montre tout le canvas
    #[serde(default)]
    pub outputs: Vec<OutputDef>,
}

fn default_canvas() -> [u32; 2] {
    [1920, 1080]
}

impl Default for Mapping {
    fn default() -> Self {
        Self { canvas: default_canvas(), outputs: Vec::new() }
    }
}

/// Une sortie vidéo : une fenêtre plein écran sur une sortie de la carte graphique.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub screen: OutputScreen,
    #[serde(default)]
    pub surfaces: Vec<Surface>,
    /// masques dessinés sur la sortie (cache noir), par-dessus toutes les surfaces
    #[serde(default)]
    pub masks: Vec<Mask>,
    /// façade vue par une webcam ou sur une photo, pour y repérer les éléments du décor (page
    /// Mapping, retour du 13/12) ; le moteur l'ignore
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facade: Option<Facade>,
}

/// Image du lieu à mapper : photo prise depuis la place du vidéoprojecteur, ou webcam branchée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Facade {
    /// chemin de la photo ; sinon la webcam `camera`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
    /// nom de la webcam (DirectShow)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<String>,
    /// calage : coins de l'image projetée tels que la caméra les voit (haut gauche, haut droit,
    /// bas droit, bas gauche), 0..1 dans l'image de la caméra
    #[serde(default = "full_quad")]
    pub corners: [[f64; 2]; 4],
}

fn full_quad() -> [[f64; 2]; 4] {
    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
}

impl Facade {
    pub fn photo(path: &str) -> Facade {
        Facade { photo: Some(path.into()), camera: None, corners: full_quad() }
    }

    pub fn camera(name: &str) -> Facade {
        Facade { photo: None, camera: Some(name.into()), corners: full_quad() }
    }
}

/// Où s'affiche une sortie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OutputScreen {
    /// 2e écran s'il existe, sinon fenêtre
    #[default]
    Auto,
    /// fenêtre sur l'écran principal (pour travailler)
    Window,
    /// plein écran sur l'écran `index` (à partir de 1)
    Screen { index: u32 },
}

/// Une surface : une zone du canvas déformée sur la sortie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Surface {
    pub id: String,
    pub name: String,
    /// zone du canvas montrée : x, y, largeur, hauteur (0..1)
    #[serde(default = "full")]
    pub source: [f64; 4],
    pub warp: Warp,
    #[serde(default = "one")]
    pub opacity: f64,
    /// fondu des bords (edge blending), en fraction de la surface : gauche, haut, droite, bas
    #[serde(default)]
    pub blend: [f64; 4],
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn full() -> [f64; 4] {
    [0.0, 0.0, 1.0, 1.0]
}
fn one() -> f64 {
    1.0
}
fn yes() -> bool {
    true
}

/// Déformation d'une surface sur la sortie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Warp {
    /// 4 coins (haut gauche, haut droit, bas droit, bas gauche) : perspective exacte
    Corners { points: [[f64; 2]; 4] },
    /// grille de `cols` × `rows` points (ligne par ligne, de haut en bas), interpolée en douceur
    /// (Catmull-Rom) : pour les surfaces courbes et les volumes
    Grid { cols: u32, rows: u32, points: Vec<[f64; 2]> },
}

/// Un masque : polygone en coordonnées de la sortie. Normal : l'intérieur est noir (cache un
/// objet, le DJ…). Inversé : seul l'intérieur reste visible.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub id: String,
    pub name: String,
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub invert: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
}

impl Surface {
    /// Surface qui montre `source` sur le rectangle `rect` (x, y, l, h) de la sortie.
    pub fn rect(id: &str, name: &str, source: [f64; 4], rect: [f64; 4]) -> Surface {
        let [x, y, w, h] = rect;
        Surface {
            id: id.into(),
            name: name.into(),
            source,
            warp: Warp::Corners { points: [[x, y], [x + w, y], [x + w, y + h], [x, y + h]] },
            opacity: 1.0,
            blend: [0.0; 4],
            enabled: true,
        }
    }
}

impl Warp {
    /// Grille régulière `cols` × `rows` qui reprend la déformation actuelle (pour passer des
    /// 4 coins à la grille sans rien déplacer).
    pub fn to_grid(&self, cols: u32, rows: u32) -> Warp {
        let (cols, rows) = (cols.clamp(2, 32), rows.clamp(2, 32));
        let mut points = Vec::with_capacity((cols * rows) as usize);
        for r in 0..rows {
            for c in 0..cols {
                let u = c as f64 / (cols - 1) as f64;
                let v = r as f64 / (rows - 1) as f64;
                points.push(self.map(u, v));
            }
        }
        Warp::Grid { cols, rows, points }
    }

    /// Point de la sortie qui montre le point (u, v) de la surface (0..1).
    pub fn map(&self, u: f64, v: f64) -> [f64; 2] {
        match self {
            Warp::Corners { points } => homography(points).map(|h| apply(&h, u, v)).unwrap_or_else(|| bilinear(points, u, v)),
            Warp::Grid { cols, rows, points } => grid_map(*cols, *rows, points, u, v),
        }
    }

    /// Contrôle : problèmes qui empêchent de dessiner (vide : tout va bien).
    pub fn validate(&self) -> Option<String> {
        let finite = |p: &[f64; 2]| p[0].is_finite() && p[1].is_finite();
        match self {
            Warp::Corners { points } if !points.iter().all(finite) => Some("coins invalides".into()),
            Warp::Grid { cols, rows, points } => {
                if *cols < 2 || *rows < 2 || *cols > 32 || *rows > 32 {
                    Some(format!("grille {cols}×{rows} (2 à 32 points par côté)"))
                } else if points.len() != (*cols * *rows) as usize {
                    Some(format!("grille {cols}×{rows} : {} points au lieu de {}", points.len(), cols * rows))
                } else if !points.iter().all(finite) {
                    Some("points de grille invalides".into())
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

/// Homographie qui envoie le carré unité (0,0) (1,0) (1,1) (0,1) sur les 4 coins (Heckbert).
pub fn homography(p: &[[f64; 2]; 4]) -> Option<[f64; 9]> {
    let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = *p;
    let (dx1, dx2, dx3) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
    let (dy1, dy2, dy3) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
    let (g, h) = if dx3.abs() < 1e-12 && dy3.abs() < 1e-12 {
        (0.0, 0.0)
    } else {
        let det = dx1 * dy2 - dx2 * dy1;
        if det.abs() < 1e-12 {
            return None;
        }
        ((dx3 * dy2 - dx2 * dy3) / det, (dx1 * dy3 - dx3 * dy1) / det)
    };
    let m = [x1 - x0 + g * x1, x3 - x0 + h * x3, x0, y1 - y0 + g * y1, y3 - y0 + h * y3, y0, g, h, 1.0];
    m.iter().all(|v| v.is_finite()).then_some(m)
}

fn apply(m: &[f64; 9], u: f64, v: f64) -> [f64; 2] {
    let w = m[6] * u + m[7] * v + m[8];
    if w.abs() < 1e-12 {
        return [m[2], m[5]];
    }
    [(m[0] * u + m[1] * v + m[2]) / w, (m[3] * u + m[4] * v + m[5]) / w]
}

fn bilinear(p: &[[f64; 2]; 4], u: f64, v: f64) -> [f64; 2] {
    let top = [p[0][0] + (p[1][0] - p[0][0]) * u, p[0][1] + (p[1][1] - p[0][1]) * u];
    let bottom = [p[3][0] + (p[2][0] - p[3][0]) * u, p[3][1] + (p[2][1] - p[3][1]) * u];
    [top[0] + (bottom[0] - top[0]) * v, top[1] + (bottom[1] - top[1]) * v]
}

/// Catmull-Rom sur une grille de points (passe par chaque point, courbe douce entre eux).
fn grid_map(cols: u32, rows: u32, points: &[[f64; 2]], u: f64, v: f64) -> [f64; 2] {
    let (cols, rows) = (cols.max(2) as usize, rows.max(2) as usize);
    if points.len() != cols * rows {
        return [u, v];
    }
    // hors de la grille : prolongement linéaire (la courbe garde sa pente aux bords)
    let inside = |c: isize, r: isize| points[r as usize * cols + c as usize];
    let col = |c: isize, r: isize| {
        let last = cols as isize - 1;
        let lerp = |a: [f64; 2], b: [f64; 2]| [2.0 * a[0] - b[0], 2.0 * a[1] - b[1]];
        if c < 0 {
            lerp(inside(0, r), inside(1, r))
        } else if c > last {
            lerp(inside(last, r), inside(last - 1, r))
        } else {
            inside(c, r)
        }
    };
    let at = |c: isize, r: isize| {
        let last = rows as isize - 1;
        let lerp = |a: [f64; 2], b: [f64; 2]| [2.0 * a[0] - b[0], 2.0 * a[1] - b[1]];
        if r < 0 {
            lerp(col(c, 0), col(c, 1))
        } else if r > last {
            lerp(col(c, last), col(c, last - 1))
        } else {
            col(c, r)
        }
    };
    let fu = u.clamp(0.0, 1.0) * (cols - 1) as f64;
    let fv = v.clamp(0.0, 1.0) * (rows - 1) as f64;
    let (c0, r0) = ((fu.floor() as isize).min(cols as isize - 2), (fv.floor() as isize).min(rows as isize - 2));
    let (tu, tv) = (fu - c0 as f64, fv - r0 as f64);
    let cr = |p0: f64, p1: f64, p2: f64, p3: f64, t: f64| {
        0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t * t * t)
    };
    let mut rowvals = [[0.0; 2]; 4];
    for (k, row) in rowvals.iter_mut().enumerate() {
        let r = r0 - 1 + k as isize;
        for d in 0..2 {
            row[d] = cr(at(c0 - 1, r)[d], at(c0, r)[d], at(c0 + 1, r)[d], at(c0 + 2, r)[d], tu);
        }
    }
    let mut out = [0.0; 2];
    for d in 0..2 {
        out[d] = cr(rowvals[0][d], rowvals[1][d], rowvals[2][d], rowvals[3][d], tv);
    }
    out
}

impl Mapping {
    /// Problèmes qui empêchent de jouer ce mapping (vide : tout va bien).
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        let [w, h] = self.canvas;
        if !(16..=8192).contains(&w) || !(16..=8192).contains(&h) {
            errors.push(format!("canvas {w}×{h} (16 à 8192 pixels par côté)"));
        }
        for o in &self.outputs {
            for s in &o.surfaces {
                if let Some(e) = s.warp.validate() {
                    errors.push(format!("sortie « {} », surface « {} » : {e}", o.name, s.name));
                }
                if !s.source.iter().all(|v| v.is_finite()) || s.source[2] <= 0.0 || s.source[3] <= 0.0 {
                    errors.push(format!("sortie « {} », surface « {} » : zone du canvas invalide", o.name, s.name));
                }
            }
            for m in &o.masks {
                if m.points.len() < 3 && m.enabled {
                    errors.push(format!("sortie « {} », masque « {} » : au moins 3 points", o.name, m.name));
                }
            }
        }
        errors
    }

    /// Mur de télés : `cols` × `rows` écrans sur une sortie, chacun recevant sa part du canvas.
    /// `gap` : espace entre les écrans (fraction de la sortie), pour compenser les bords.
    pub fn tv_wall(output_id: &str, name: &str, cols: u32, rows: u32, gap: f64) -> OutputDef {
        let (cols, rows) = (cols.max(1), rows.max(1));
        let gap = gap.clamp(0.0, 0.2);
        let (cw, ch) = (1.0 / cols as f64, 1.0 / rows as f64);
        let mut surfaces = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                let source = [c as f64 * cw, r as f64 * ch, cw, ch];
                let rect = [c as f64 * cw + gap / 2.0, r as f64 * ch + gap / 2.0, cw - gap, ch - gap];
                surfaces.push(Surface::rect(&format!("{output_id}-tv{}", r * cols + c + 1), &format!("Télé {}", r * cols + c + 1), source, rect));
            }
        }
        OutputDef { id: output_id.into(), name: name.into(), screen: OutputScreen::Auto, surfaces, masks: Vec::new(), facade: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn corners_are_exact_and_perspective_correct() {
        let pts = [[0.1, 0.2], [0.8, 0.1], [0.9, 0.9], [0.2, 0.7]];
        let w = Warp::Corners { points: pts };
        assert!(close(w.map(0.0, 0.0), pts[0]));
        assert!(close(w.map(1.0, 0.0), pts[1]));
        assert!(close(w.map(1.0, 1.0), pts[2]));
        assert!(close(w.map(0.0, 1.0), pts[3]));
        // perspective : les lignes droites restent droites (3 points alignés sur u = 0,5)
        let (a, b, c) = (w.map(0.5, 0.0), w.map(0.5, 0.5), w.map(0.5, 1.0));
        let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        assert!(cross.abs() < 1e-9);
        // rectangle : identité affine
        let r = Warp::Corners { points: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] };
        assert!(close(r.map(0.25, 0.75), [0.25, 0.75]));
    }

    #[test]
    fn grid_passes_through_its_points_and_matches_corners() {
        let corners = Warp::Corners { points: [[0.1, 0.1], [0.9, 0.15], [0.85, 0.9], [0.1, 0.85]] };
        let grid = corners.to_grid(4, 3);
        let Warp::Grid { points, .. } = &grid else { panic!() };
        assert_eq!(points.len(), 12);
        assert!(close(grid.map(0.0, 0.0), [0.1, 0.1]));
        assert!(close(grid.map(1.0, 1.0), [0.85, 0.9]));
        assert!(close(grid.map(1.0 / 3.0, 0.5), points[5]));
        // entre les points, proche de la perspective
        let (g, c) = (grid.map(0.4, 0.3), corners.map(0.4, 0.3));
        assert!((g[0] - c[0]).abs() < 0.01 && (g[1] - c[1]).abs() < 0.01, "{g:?} / {c:?}");
        assert!(Warp::Grid { cols: 3, rows: 3, points: vec![[0.0, 0.0]; 8] }.validate().is_some());
    }

    #[test]
    fn tv_wall_covers_the_canvas() {
        let o = Mapping::tv_wall("o1", "Mur", 3, 2, 0.0);
        assert_eq!(o.surfaces.len(), 6);
        let s = &o.surfaces[4]; // 2e ligne, 2e colonne
        assert!((s.source[0] - 1.0 / 3.0).abs() < 1e-9 && (s.source[1] - 0.5).abs() < 1e-9);
        assert!(close(s.warp.map(0.0, 0.0), [1.0 / 3.0, 0.5]));
        let mut m = Mapping::default();
        m.outputs.push(o);
        assert!(m.validate().is_empty());
        assert!(homography(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]]).is_none(), "coins alignés");
    }
}
