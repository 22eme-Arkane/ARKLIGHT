//! Médias d'ArkLight : lecture des en-têtes QuickTime (`mov`), écriture HAP (`hap`), FFmpeg
//! (`ffmpeg` : tous les autres formats) et description d'un fichier (`probe`), partagés par le
//! moteur (lecture des clips) et l'interface (page Médias, conversion).

pub mod ffmpeg;
pub mod hap;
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

/// Décrit un média : en-tête QuickTime / MP4 lu directement (rapide), sinon FFmpeg (tous les
/// autres formats et les images ; réponse gardée tant que le fichier ne change pas).
pub fn probe(path: &Path) -> Result<MediaInfo, String> {
    match mov::open(path) {
        Ok(t) => Ok(MediaInfo {
            codec: t.codec_name(),
            hap: HAP_CODECS.iter().any(|c| **c == t.codec),
            width: t.width,
            height: t.height,
            fps: t.fps,
            frames: t.samples.len(),
            duration: t.duration(),
        }),
        Err(e) => match ffmpeg::probe_cached(path) {
            Ok(p) => Ok(MediaInfo { codec: p.codec.clone(), hap: false, width: p.width, height: p.height, fps: p.fps, frames: p.frames() as usize, duration: p.duration }),
            Err(e2) => Err(if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("mov")) { e } else { e2 }),
        },
    }
}

/// Média optimisé d'un média : « nom_HAP.mov » dans le même dossier (rien pour un média qui en
/// est déjà un).
pub fn optimized_path(path: &Path) -> Option<std::path::PathBuf> {
    let stem = path.file_stem()?.to_string_lossy();
    if stem.ends_with("_HAP") {
        return None;
    }
    Some(path.with_file_name(format!("{stem}_HAP.mov")))
}
