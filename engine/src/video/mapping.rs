//! Mapping préparé : maillages des surfaces et masques des sorties, calculés au chargement du show
//! (jamais dans la boucle de rendu). La sortie vidéo n'a plus qu'à les envoyer à la carte
//! graphique quand le show change, puis à les dessiner.

use arklight_live_protocol::mapping::{Mapping, OutputScreen, Surface};

/// Subdivisions d'une surface par côté : la perspective et les courbes restent lisses.
const MESH: u32 = 32;
/// Résolution des masques (proportions du canvas) : adoucie par le filtrage de la carte graphique.
const MASK_WIDTH: u32 = 960;

/// Sommet d'une surface (même disposition que `mapping.wgsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// position sur la sortie (0..1, origine en haut à gauche)
    pub pos: [f32; 2],
    /// point du canvas montré (0..1)
    pub uv: [f32; 2],
    /// position dans la surface (0..1), pour les fondus de bords et la mire
    pub local: [f32; 2],
    /// opacité, numéro de la surface (couleur de la mire), inutilisés
    pub params: [f32; 4],
    /// fondus des bords : gauche, haut, droite, bas
    pub blend: [f32; 4],
}

/// Masque d'une sortie : 255 = visible, 0 = caché.
#[derive(Debug, Clone, PartialEq)]
pub struct MaskBitmap {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PreparedOutput {
    pub id: String,
    pub name: String,
    pub screen: OutputScreen,
    /// triangles de toutes les surfaces actives, dans l'ordre (les suivantes par-dessus)
    pub vertices: Vec<Vertex>,
    /// masque (aucun : tout est visible)
    pub mask: Option<MaskBitmap>,
    pub surfaces: usize,
}

#[derive(Debug, Clone)]
pub struct PreparedMapping {
    pub canvas: [u32; 2],
    pub outputs: Vec<PreparedOutput>,
    /// mapping vide : une sortie par défaut, tout le canvas en plein écran
    pub default: bool,
}

impl PreparedMapping {
    /// Prépare un mapping (le show a déjà été validé).
    pub fn new(m: &Mapping) -> PreparedMapping {
        let canvas = [m.canvas[0].clamp(16, 8192), m.canvas[1].clamp(16, 8192)];
        if m.outputs.is_empty() {
            let full = Surface::rect("plein", "Plein écran", [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
            let out = PreparedOutput { id: "sortie".into(), name: "Sortie".into(), screen: OutputScreen::Auto, vertices: mesh(&full, 0), mask: None, surfaces: 1 };
            return PreparedMapping { canvas, outputs: vec![out], default: true };
        }
        let mask_size = [MASK_WIDTH, (MASK_WIDTH as u64 * canvas[1] as u64 / canvas[0] as u64).clamp(16, 4096) as u32];
        let outputs = m
            .outputs
            .iter()
            .map(|o| {
                let mut vertices = Vec::new();
                let mut count = 0;
                for (i, s) in o.surfaces.iter().filter(|s| s.enabled).enumerate() {
                    vertices.extend(mesh(s, i));
                    count += 1;
                }
                let masks: Vec<_> = o.masks.iter().filter(|m| m.enabled && m.points.len() >= 3).collect();
                let mask = (!masks.is_empty()).then(|| {
                    let mut bitmap = MaskBitmap { width: mask_size[0], height: mask_size[1], data: vec![255; (mask_size[0] * mask_size[1]) as usize] };
                    for m in masks {
                        fill_polygon(&mut bitmap, &m.points, m.invert);
                    }
                    bitmap
                });
                PreparedOutput { id: o.id.clone(), name: o.name.clone(), screen: o.screen, vertices, mask, surfaces: count }
            })
            .collect();
        PreparedMapping { canvas, outputs, default: false }
    }
}

/// Maillage d'une surface : `MESH` × `MESH` carreaux, deux triangles chacun.
pub fn mesh(s: &Surface, index: usize) -> Vec<Vertex> {
    let n = MESH;
    let [sx, sy, sw, sh] = s.source;
    let opacity = if s.opacity.is_finite() { s.opacity.clamp(0.0, 1.0) } else { 1.0 } as f32;
    let blend = s.blend.map(|b| if b.is_finite() { b.clamp(0.0, 0.5) as f32 } else { 0.0 });
    let vertex = |i: u32, j: u32| {
        let (u, v) = (i as f64 / n as f64, j as f64 / n as f64);
        let p = s.warp.map(u, v);
        Vertex {
            pos: [p[0] as f32, p[1] as f32],
            uv: [(sx + u * sw) as f32, (sy + v * sh) as f32],
            local: [u as f32, v as f32],
            params: [opacity, index as f32, 0.0, 0.0],
            blend,
        }
    };
    let mut out = Vec::with_capacity((n * n * 6) as usize);
    for j in 0..n {
        for i in 0..n {
            let (a, b, c, d) = (vertex(i, j), vertex(i + 1, j), vertex(i + 1, j + 1), vertex(i, j + 1));
            out.extend([a, b, c, a, c, d]);
        }
    }
    out
}

/// Remplit un polygone (règle pair-impair) : normal → caché à l'intérieur ; inversé → caché à
/// l'extérieur.
fn fill_polygon(bitmap: &mut MaskBitmap, points: &[[f64; 2]], invert: bool) {
    let (w, h) = (bitmap.width as usize, bitmap.height as usize);
    let pts: Vec<(f64, f64)> = points.iter().filter(|p| p[0].is_finite() && p[1].is_finite()).map(|p| (p[0] * w as f64, p[1] * h as f64)).collect();
    if pts.len() < 3 {
        return;
    }
    let mut xs: Vec<f64> = Vec::with_capacity(pts.len());
    for y in 0..h {
        let fy = y as f64 + 0.5;
        xs.clear();
        for k in 0..pts.len() {
            let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
            if (a.1 <= fy && b.1 > fy) || (b.1 <= fy && a.1 > fy) {
                xs.push(a.0 + (fy - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        xs.sort_by(f64::total_cmp);
        let row = &mut bitmap.data[y * w..(y + 1) * w];
        let inside_at = |x: usize| {
            let fx = x as f64 + 0.5;
            xs.chunks(2).any(|c| c.len() == 2 && fx >= c[0] && fx < c[1])
        };
        for (x, px) in row.iter_mut().enumerate() {
            let inside = inside_at(x);
            if inside != invert {
                *px = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_live_protocol::mapping::{Mask, OutputDef, Warp};

    #[test]
    fn empty_mapping_is_one_full_screen_output() {
        let p = PreparedMapping::new(&Mapping::default());
        assert!(p.default);
        assert_eq!(p.outputs.len(), 1);
        let v = &p.outputs[0].vertices;
        assert_eq!(v.len(), (MESH * MESH * 6) as usize);
        assert_eq!(v[0].pos, [0.0, 0.0]);
        assert_eq!(v[0].uv, [0.0, 0.0]);
        let last = v[v.len() - 4]; // coin bas droit du dernier carreau
        assert_eq!((last.pos, last.uv), ([1.0, 1.0], [1.0, 1.0]));
    }

    #[test]
    fn surface_mesh_follows_warp_and_source() {
        let s = Surface {
            id: "s".into(),
            name: "s".into(),
            source: [0.5, 0.0, 0.5, 0.5],
            warp: Warp::Corners { points: [[0.1, 0.1], [0.6, 0.2], [0.7, 0.8], [0.0, 0.9]] },
            opacity: 0.5,
            blend: [0.1, 0.0, 0.0, 0.0],
            enabled: true,
        };
        let v = mesh(&s, 2);
        assert_eq!(v[0].pos, [0.1, 0.1]);
        assert_eq!(v[0].uv, [0.5, 0.0]);
        assert_eq!(v[0].params[..2], [0.5, 2.0]);
        assert_eq!(v[0].blend[0], 0.1);
        let br = v.iter().find(|x| x.local == [1.0, 1.0]).unwrap();
        assert!((br.pos[0] - 0.7).abs() < 1e-6 && (br.pos[1] - 0.8).abs() < 1e-6);
        assert_eq!(br.uv, [1.0, 0.5]);
    }

    #[test]
    fn masks_hide_inside_or_outside() {
        let mut m = Mapping::default();
        let mut o = OutputDef { id: "o".into(), name: "o".into(), screen: OutputScreen::Window, surfaces: vec![], masks: vec![], facade: None };
        // carré caché au centre
        o.masks.push(Mask { id: "m".into(), name: "DJ".into(), points: vec![[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]], invert: false, enabled: true });
        m.outputs.push(o.clone());
        let p = PreparedMapping::new(&m);
        let mask = p.outputs[0].mask.as_ref().unwrap();
        let at = |x: f64, y: f64| mask.data[(y * mask.height as f64) as usize * mask.width as usize + (x * mask.width as f64) as usize];
        assert_eq!(at(0.5, 0.5), 0);
        assert_eq!(at(0.1, 0.1), 255);
        // inversé : seul l'intérieur reste
        o.masks[0].invert = true;
        m.outputs[0] = o;
        let p = PreparedMapping::new(&m);
        let mask = p.outputs[0].mask.as_ref().unwrap();
        let at = |x: f64, y: f64| mask.data[(y * mask.height as f64) as usize * mask.width as usize + (x * mask.width as f64) as usize];
        assert_eq!((at(0.5, 0.5), at(0.1, 0.1)), (255, 0));
    }
}
