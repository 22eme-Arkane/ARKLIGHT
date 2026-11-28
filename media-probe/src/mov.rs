//! Lecture minimale d'un conteneur QuickTime (.mov) : la première piste vidéo, sa table
//! d'images (position et taille de chaque image dans le fichier) et sa cadence.
//!
//! Seul l'en-tête (`moov`) est lu en mémoire ; les images sont lues à la demande.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Track {
    /// code du format (« Hap1 », « Hap5 », « HapY »…)
    pub codec: [u8; 4],
    pub width: u32,
    pub height: u32,
    /// images par seconde
    pub fps: f64,
    /// (position, taille) de chaque image
    pub samples: Vec<(u64, u32)>,
}

impl Track {
    pub fn codec_name(&self) -> String {
        String::from_utf8_lossy(&self.codec).into_owned()
    }

    pub fn duration(&self) -> f64 {
        if self.fps > 0.0 { self.samples.len() as f64 / self.fps } else { 0.0 }
    }
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// Atomes enfants d'un bloc : (type, contenu).
fn atoms(mut b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    while b.len() >= 8 {
        let Some(size32) = be32(b, 0) else { break };
        let mut kind = [0u8; 4];
        kind.copy_from_slice(&b[4..8]);
        let (header, size) = match size32 {
            0 => (8usize, b.len()),
            1 => match be64(b, 8) {
                Some(s) => (16usize, usize::try_from(s).unwrap_or(usize::MAX)),
                None => break,
            },
            s => (8usize, s as usize),
        };
        if size < header || size > b.len() {
            break;
        }
        out.push((kind, &b[header..size]));
        b = &b[size..];
    }
    out
}

fn child<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    atoms(b).into_iter().find(|(k, _)| k == kind).map(|(_, d)| d)
}

/// Ouvre un fichier et trouve sa piste vidéo.
pub fn open(path: &Path) -> Result<Track, String> {
    let mut f = File::open(path).map_err(|e| format!("ouverture impossible : {e}"))?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    // parcours des atomes de premier niveau sans lire les images (mdat)
    let mut pos = 0u64;
    let mut moov: Option<Vec<u8>> = None;
    while pos + 8 <= len {
        f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let mut h = [0u8; 16];
        f.read_exact(&mut h[..8]).map_err(|e| e.to_string())?;
        let size32 = be32(&h, 0).unwrap_or(0);
        let (header, size) = match size32 {
            0 => (8, len - pos),
            1 => {
                f.read_exact(&mut h[8..16]).map_err(|e| e.to_string())?;
                (16, be64(&h, 8).unwrap_or(0))
            }
            s => (8, s as u64),
        };
        if size < header || pos + size > len {
            return Err("fichier MOV abîmé (taille d'atome incohérente)".into());
        }
        if &h[4..8] == b"moov" {
            let body = size - header;
            if body > 256 * 1024 * 1024 {
                return Err("en-tête MOV trop grand".into());
            }
            let mut buf = vec![0u8; body as usize];
            f.read_exact(&mut buf).map_err(|e| e.to_string())?;
            moov = Some(buf);
            break;
        }
        pos += size;
    }
    let moov = moov.ok_or("pas d'en-tête « moov » : ce n'est pas un fichier QuickTime lisible")?;
    parse_moov(&moov)
}

fn parse_moov(moov: &[u8]) -> Result<Track, String> {
    for (kind, trak) in atoms(moov) {
        if &kind != b"trak" {
            continue;
        }
        let Some(mdia) = child(trak, b"mdia") else { continue };
        let handler = child(mdia, b"hdlr").and_then(|h| h.get(8..12));
        if handler != Some(b"vide") {
            continue;
        }
        let mdhd = child(mdia, b"mdhd").ok_or("mdhd manquant")?;
        let timescale = if mdhd.first() == Some(&1) { be32(mdhd, 20) } else { be32(mdhd, 12) }.unwrap_or(0);
        let stbl = child(mdia, b"minf").and_then(|m| child(m, b"stbl")).ok_or("stbl manquant")?;
        return parse_stbl(stbl, timescale);
    }
    Err("aucune piste vidéo".into())
}

fn parse_stbl(stbl: &[u8], timescale: u32) -> Result<Track, String> {
    let bad = |what: &str| format!("table « {what} » abîmée");
    // description : format et taille
    let stsd = child(stbl, b"stsd").ok_or_else(|| bad("stsd"))?;
    let entry = stsd.get(8..).ok_or_else(|| bad("stsd"))?;
    let mut codec = [0u8; 4];
    codec.copy_from_slice(entry.get(4..8).ok_or_else(|| bad("stsd"))?);
    let width = be16(entry, 32).ok_or_else(|| bad("stsd"))? as u32;
    let height = be16(entry, 34).ok_or_else(|| bad("stsd"))? as u32;

    // tailles
    let stsz = child(stbl, b"stsz").ok_or_else(|| bad("stsz"))?;
    let fixed = be32(stsz, 4).ok_or_else(|| bad("stsz"))?;
    let count = be32(stsz, 8).ok_or_else(|| bad("stsz"))? as usize;
    if count > 10_000_000 {
        return Err(bad("stsz"));
    }
    let sizes: Vec<u32> = if fixed != 0 {
        vec![fixed; count]
    } else {
        (0..count).map(|i| be32(stsz, 12 + i * 4)).collect::<Option<_>>().ok_or_else(|| bad("stsz"))?
    };

    // blocs (chunks) : position de chacun
    let offsets: Vec<u64> = if let Some(stco) = child(stbl, b"stco") {
        let n = be32(stco, 4).ok_or_else(|| bad("stco"))? as usize;
        (0..n).map(|i| be32(stco, 8 + i * 4).map(u64::from)).collect::<Option<_>>().ok_or_else(|| bad("stco"))?
    } else if let Some(co64) = child(stbl, b"co64") {
        let n = be32(co64, 4).ok_or_else(|| bad("co64"))? as usize;
        (0..n).map(|i| be64(co64, 8 + i * 8)).collect::<Option<_>>().ok_or_else(|| bad("co64"))?
    } else {
        return Err(bad("stco"));
    };

    // images par bloc
    let stsc = child(stbl, b"stsc").ok_or_else(|| bad("stsc"))?;
    let n = be32(stsc, 4).ok_or_else(|| bad("stsc"))? as usize;
    let runs: Vec<(u32, u32)> =
        (0..n).map(|i| Some((be32(stsc, 8 + i * 12)?, be32(stsc, 12 + i * 12)?))).collect::<Option<_>>().ok_or_else(|| bad("stsc"))?;

    let mut samples = Vec::with_capacity(count);
    let mut s = 0usize;
    for (ci, &chunk_off) in offsets.iter().enumerate() {
        let chunk_no = ci as u32 + 1;
        let per_chunk = runs.iter().rev().find(|(first, _)| *first <= chunk_no).map(|r| r.1).unwrap_or(0);
        let mut off = chunk_off;
        for _ in 0..per_chunk {
            let Some(&size) = sizes.get(s) else { break };
            samples.push((off, size));
            off += size as u64;
            s += 1;
        }
    }
    if samples.is_empty() {
        return Err("aucune image dans la piste".into());
    }

    // cadence (durée totale / nombre d'images)
    let stts = child(stbl, b"stts").ok_or_else(|| bad("stts"))?;
    let n = be32(stts, 4).ok_or_else(|| bad("stts"))? as usize;
    let mut total: u64 = 0;
    let mut frames: u64 = 0;
    for i in 0..n {
        let c = be32(stts, 8 + i * 8).ok_or_else(|| bad("stts"))? as u64;
        let d = be32(stts, 12 + i * 8).ok_or_else(|| bad("stts"))? as u64;
        total += c * d;
        frames += c;
    }
    let fps = if total > 0 && timescale > 0 { frames as f64 * timescale as f64 / total as f64 } else { 30.0 };

    Ok(Track { codec, width, height, fps, samples })
}
