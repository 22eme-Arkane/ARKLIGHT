//! Couleurs de la vidéo pour la lumière : image réduite du canvas (relue de la carte graphique
//! par la sortie vidéo, ~30 fois par seconde), moyennes par zone pour le pixel mapping, palette
//! des 5 couleurs dominantes (calculée à part, deux fois par seconde).

/// Taille de l'image réduite du canvas.
pub const THUMB_WIDTH: u32 = 128;
pub const THUMB_HEIGHT: u32 = 72;

#[derive(Debug, Clone, PartialEq)]
pub struct VideoColors {
    pub width: u32,
    pub height: u32,
    /// RVB, 3 octets par point, ligne par ligne
    pub rgb: Vec<u8>,
    /// couleurs dominantes (0..1), de la plus présente à la moins présente
    pub palette: [[f64; 3]; 5],
}

impl Default for VideoColors {
    fn default() -> Self {
        Self { width: 0, height: 0, rgb: Vec::new(), palette: [[0.0; 3]; 5] }
    }
}

impl VideoColors {
    /// Image réduite d'une image RVBA (moyenne de chaque bloc) : pour les essais et la mire.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> VideoColors {
        let (tw, th) = (THUMB_WIDTH, THUMB_HEIGHT);
        let mut rgb = vec![0u8; (tw * th * 3) as usize];
        for ty in 0..th {
            for tx in 0..tw {
                let (x0, x1) = ((tx * width / tw) as usize, (((tx + 1) * width / tw).max(tx * width / tw + 1)) as usize);
                let (y0, y1) = ((ty * height / th) as usize, (((ty + 1) * height / th).max(ty * height / th + 1)) as usize);
                let mut sum = [0u64; 3];
                let mut n = 0u64;
                for y in y0..y1.min(height as usize) {
                    for x in x0..x1.min(width as usize) {
                        let i = (y * width as usize + x) * 4;
                        if let Some(px) = rgba.get(i..i + 3) {
                            for c in 0..3 {
                                sum[c] += px[c] as u64;
                            }
                            n += 1;
                        }
                    }
                }
                let o = ((ty * tw + tx) * 3) as usize;
                for c in 0..3 {
                    rgb[o + c] = (sum[c] / n.max(1)) as u8;
                }
            }
        }
        VideoColors { width: tw, height: th, rgb, palette: [[0.0; 3]; 5] }
    }

    /// Couleur moyenne (0..1) de la zone (x, y, largeur, hauteur en 0..1) ; noir sans image.
    pub fn average(&self, area: [f64; 4]) -> [f64; 3] {
        if self.width == 0 || self.height == 0 || self.rgb.len() < (self.width * self.height * 3) as usize {
            return [0.0; 3];
        }
        let (w, h) = (self.width as f64, self.height as f64);
        let clamp = |v: f64, max: f64| if v.is_finite() { v.clamp(0.0, max) } else { 0.0 };
        // bornes tolérantes aux arrondis (5/9 × 72 vaut 39,999… et non 40)
        let x0 = clamp((area[0] * w + 1e-6).floor(), w - 1.0) as usize;
        let y0 = clamp((area[1] * h + 1e-6).floor(), h - 1.0) as usize;
        let x1 = (clamp(((area[0] + area[2]) * w - 1e-6).ceil(), w) as usize).max(x0 + 1).min(self.width as usize);
        let y1 = (clamp(((area[1] + area[3]) * h - 1e-6).ceil(), h) as usize).max(y0 + 1).min(self.height as usize);
        let mut sum = [0u32; 3];
        let mut n = 0u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * self.width as usize + x) * 3;
                for c in 0..3 {
                    sum[c] += self.rgb[i + c] as u32;
                }
                n += 1;
            }
        }
        let n = n.max(1) as f64 * 255.0;
        [sum[0] as f64 / n, sum[1] as f64 / n, sum[2] as f64 / n]
    }

    /// Palette : 5 couleurs dominantes (k-moyennes sur les points assez lumineux).
    pub fn compute_palette(&self) -> [[f64; 3]; 5] {
        let pts: Vec<[f64; 3]> = self
            .rgb
            .chunks_exact(3)
            .step_by(2)
            .map(|p| [p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0])
            .filter(|p| p[0].max(p[1]).max(p[2]) > 0.08)
            .collect();
        let mut centers = [[0.0; 3]; 5];
        if pts.is_empty() {
            return centers;
        }
        // départ : points répartis dans la liste
        for (k, c) in centers.iter_mut().enumerate() {
            *c = pts[k * pts.len() / 5];
        }
        let mut counts = [0usize; 5];
        for _ in 0..8 {
            let mut sums = [[0.0; 3]; 5];
            counts = [0; 5];
            for p in &pts {
                let k = nearest(&centers, p);
                for c in 0..3 {
                    sums[k][c] += p[c];
                }
                counts[k] += 1;
            }
            for k in 0..5 {
                if counts[k] > 0 {
                    for c in 0..3 {
                        centers[k][c] = sums[k][c] / counts[k] as f64;
                    }
                }
            }
        }
        let mut order: Vec<usize> = (0..5).collect();
        order.sort_by(|a, b| counts[*b].cmp(&counts[*a]));
        let mut out = [[0.0; 3]; 5];
        for (i, k) in order.into_iter().enumerate() {
            out[i] = centers[k];
        }
        out
    }
}

fn nearest(centers: &[[f64; 3]; 5], p: &[f64; 3]) -> usize {
    let d = |c: &[f64; 3]| (c[0] - p[0]).powi(2) + (c[1] - p[1]).powi(2) + (c[2] - p[2]).powi(2);
    (0..5).min_by(|a, b| d(&centers[*a]).total_cmp(&d(&centers[*b]))).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_and_palette() {
        // moitié gauche rouge, moitié droite bleue
        let (w, h) = (256u32, 144u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(if x < w / 2 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
            }
        }
        let v = VideoColors::from_rgba(w, h, &rgba);
        assert_eq!(v.average([0.0, 0.0, 0.5, 1.0]), [1.0, 0.0, 0.0]);
        assert_eq!(v.average([0.5, 0.0, 0.5, 1.0]), [0.0, 0.0, 1.0]);
        let mid = v.average([0.0, 0.0, 1.0, 1.0]);
        assert!((mid[0] - 0.5).abs() < 0.01 && (mid[2] - 0.5).abs() < 0.01);
        let pal = v.compute_palette();
        assert!(pal.iter().any(|c| c[0] > 0.95 && c[2] < 0.05));
        assert!(pal.iter().any(|c| c[2] > 0.95 && c[0] < 0.05));
        assert_eq!(VideoColors::default().average([0.0, 0.0, 1.0, 1.0]), [0.0; 3]);
        // zone dont le bord tombe sur 39,999… : pas de ligne de trop
        let mut stripes = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                stripes[i..i + 4].copy_from_slice(if y * 9 < h * 5 { &[255, 255, 255, 255] } else { &[0, 0, 0, 255] });
            }
        }
        let v = VideoColors::from_rgba(w, h, &stripes);
        assert_eq!(v.average([0.0, 5.0 / 9.0, 1.0, 1.0 / 9.0]), [0.0; 3]);
    }
}
