//! Moniteurs (aperçu et sortie) et vignettes des projets. Les images de la sortie arrivent du
//! moteur ; en attendant la première, rien n'est écrit.

use std::cell::RefCell;
use std::path::Path;

thread_local! {
    /// dernière image de la sortie (RVBA, largeur, hauteur)
    static PROGRAM: RefCell<Option<(Vec<u8>, u32, u32)>> = const { RefCell::new(None) };
}

/// Garde la dernière image de la sortie (vignettes des projets).
#[allow(dead_code)]
pub fn set_program_frame(rgba: Vec<u8>, w: u32, h: u32) {
    PROGRAM.with(|p| *p.borrow_mut() = Some((rgba, w, h)));
}

/// Écrit la vignette d'un projet (image de la sortie, en PNG), s'il y en a une.
pub fn save_thumbnail(path: &Path) {
    PROGRAM.with(|p| {
        let p = p.borrow();
        let Some((rgba, w, h)) = p.as_ref() else { return };
        let Ok(file) = std::fs::File::create(path) else { return };
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), *w, *h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = enc.write_header() {
            let _ = writer.write_image_data(rgba);
        }
    });
}
