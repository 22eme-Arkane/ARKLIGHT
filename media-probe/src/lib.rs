//! Médias d'ARKLIGHT LIVE : lecture des en-têtes QuickTime (`mov`) et description d'un fichier
//! (`probe`), partagées par le moteur (lecture des clips) et l'interface (page Médias).

pub mod mov;

use std::path::Path;

/// Codes de piste des variantes HAP.
pub const HAP_CODECS: [&[u8; 4]; 5] = [b"Hap1", b"Hap5", b"HapY", b"HapM", b"Hap7"];

/// Ce que l'interface affiche d'un média.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    /// code du format (« Hap1 », « avc1 »…)
    pub codec: String,
    /// lisible en direct par le moteur (HAP)
    pub hap: bool,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub frames: usize,
    /// durée en secondes
    pub duration: f64,
}

/// Lit l'en-tête d'un fichier vidéo QuickTime / MP4 (sans lire les images).
pub fn probe(path: &Path) -> Result<MediaInfo, String> {
    let t = mov::open(path)?;
    Ok(MediaInfo {
        codec: t.codec_name(),
        hap: HAP_CODECS.iter().any(|c| **c == t.codec),
        width: t.width,
        height: t.height,
        fps: t.fps,
        frames: t.samples.len(),
        duration: t.duration(),
    })
}
