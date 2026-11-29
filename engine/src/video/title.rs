//! Titrage (V6) : un clip vidéo peut porter un texte au lieu d'un média. Le texte est dessiné
//! **au chargement du show** (jamais pendant le rendu) dans une image RVBA transparente de la
//! taille du canvas, puis composé comme une couche vidéo (fondus, opacité, grille live).
//! Police : celle demandée (nom de fichier dans `C:\Windows\Fonts` ou chemin), sinon Segoe UI gras,
//! sinon Arial gras ; une ombre portée garde le texte lisible sur une vidéo claire.

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use arklight_live_protocol::show::Title;
use std::path::{Path, PathBuf};

/// Polices essayées quand le titre n'en demande pas (ou que la sienne est introuvable).
const FALLBACK_FONTS: [&str; 3] = ["segoeuib.ttf", "arialbd.ttf", "arial.ttf"];

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(windir) = std::env::var("WINDIR") {
        dirs.push(Path::new(&windir).join("Fonts"));
    }
    dirs.push(PathBuf::from(r"C:\Windows\Fonts"));
    dirs
}

fn load_font(name: &str) -> Result<FontVec, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if !name.trim().is_empty() {
        let p = PathBuf::from(name.trim());
        if p.is_absolute() {
            candidates.push(p);
        } else {
            candidates.extend(font_dirs().iter().map(|d| d.join(name.trim())));
        }
    }
    for f in FALLBACK_FONTS {
        candidates.extend(font_dirs().iter().map(|d| d.join(f)));
    }
    for path in candidates {
        if let Ok(bytes) = std::fs::read(&path)
            && let Ok(font) = FontVec::try_from_vec(bytes)
        {
            return Ok(font);
        }
    }
    Err("aucune police trouvée (Segoe UI, Arial)".into())
}

/// Dessine le titre dans une image RVBA (couleur non prémultipliée) de `width` × `height`.
pub fn render(title: &Title, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let font = load_font(&title.font)?;
    let (w, h) = (width as usize, height as usize);
    let mut alpha = vec![0f32; w * h];
    let mut shadow = vec![0f32; w * h];
    let px = (title.size.clamp(0.01, 1.0) * height as f64) as f32;
    let scaled = font.as_scaled(PxScale::from(px));
    let lines: Vec<&str> = title.text.lines().collect();
    let line_h = scaled.height() + scaled.line_gap();
    let block_h = line_h * lines.len().max(1) as f32;
    let (cx, cy) = (title.position[0].clamp(0.0, 1.0) as f32 * width as f32, title.position[1].clamp(0.0, 1.0) as f32 * height as f32);
    let offset = (px * 0.05).max(1.0);
    for (n, line) in lines.iter().enumerate() {
        // largeur de la ligne (avances et crénage) pour la centrer
        let mut line_w = 0.0;
        let mut prev = None;
        for c in line.chars() {
            let id = scaled.glyph_id(c);
            if let Some(p) = prev {
                line_w += scaled.kern(p, id);
            }
            line_w += scaled.h_advance(id);
            prev = Some(id);
        }
        let mut x = cx - line_w / 2.0;
        let baseline = cy - block_h / 2.0 + n as f32 * line_h + scaled.ascent();
        let mut prev = None;
        for c in line.chars() {
            let id = scaled.glyph_id(c);
            if let Some(p) = prev {
                x += scaled.kern(p, id);
            }
            let glyph = id.with_scale_and_position(PxScale::from(px), point(x, baseline));
            x += scaled.h_advance(id);
            prev = Some(id);
            let Some(outline) = font.outline_glyph(glyph) else { continue };
            let b = outline.px_bounds();
            for (buf, dx) in [(&mut shadow, offset), (&mut alpha, 0.0)] {
                outline.draw(|gx, gy, cov| {
                    let (xx, yy) = (b.min.x + gx as f32 + dx, b.min.y + gy as f32 + dx);
                    if xx >= 0.0 && yy >= 0.0 && (xx as usize) < w && (yy as usize) < h {
                        let i = yy as usize * w + xx as usize;
                        buf[i] = buf[i].max(cov);
                    }
                });
            }
        }
    }
    let c = title.color.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    let mut out = vec![0u8; w * h * 4];
    for i in 0..w * h {
        let (a, s) = (alpha[i], shadow[i] * 0.6);
        // texte par-dessus son ombre noire
        let total = a + s * (1.0 - a);
        if total <= 0.0 {
            continue;
        }
        let k = a / total;
        out[i * 4] = (c[0] as f32 * k).round() as u8;
        out[i * 4 + 1] = (c[1] as f32 * k).round() as u8;
        out[i * 4 + 2] = (c[2] as f32 * k).round() as u8;
        out[i * 4 + 3] = (total.min(1.0) * 255.0).round() as u8;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_is_drawn_centered() {
        let t = Title { text: "ARKLIGHT".into(), ..Title::default() };
        let Ok(img) = render(&t, 320, 180) else {
            return; // pas de police Windows sur cette machine
        };
        assert_eq!(img.len(), 320 * 180 * 4);
        let lit: Vec<(usize, usize)> = (0..320 * 180).filter(|i| img[i * 4 + 3] > 128).map(|i| (i % 320, i / 320)).collect();
        assert!(lit.len() > 200, "texte dessiné");
        let mx = lit.iter().map(|p| p.0).sum::<usize>() as f64 / lit.len() as f64;
        let my = lit.iter().map(|p| p.1).sum::<usize>() as f64 / lit.len() as f64;
        assert!((mx - 160.0).abs() < 12.0 && (my - 90.0).abs() < 12.0, "centré : {mx:.0}, {my:.0}");
        // coins transparents
        assert_eq!(img[3], 0);
    }
}
