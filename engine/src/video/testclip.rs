//! Clip de test HAP (.mov) fabriqué par le moteur, pour essayer la sortie vidéo sans avoir
//! d'encodeur HAP sous la main : `arklight-live-engine --make-test-clip test.mov`.
//!
//! Image : dégradé qui tourne, barre blanche qui traverse l'écran à chaque temps et quatre cases
//! en haut qui montrent le temps en cours (les mêmes que le flash du PAR).

use super::hap::{TexFormat, encode_simple};
use std::io::Write;
use std::path::Path;

pub struct TestClip {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// tempo auquel le clip a été « tourné » : sa longueur fait `beats` temps à ce tempo
    pub bpm: f64,
    pub beats: u32,
}

impl Default for TestClip {
    fn default() -> Self {
        Self { width: 640, height: 360, fps: 30, bpm: 120.0, beats: 8 }
    }
}

fn rgb565(r: f64, g: f64, b: f64) -> u16 {
    let q = |v: f64, bits: u32| (v.clamp(0.0, 1.0) * ((1 << bits) - 1) as f64).round() as u16;
    (q(r, 5) << 11) | (q(g, 6) << 5) | q(b, 5)
}

fn hue(h: f64) -> (f64, f64, f64) {
    let h = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    }
}

impl TestClip {
    pub fn frame_count(&self) -> u32 {
        ((self.beats as f64 * 60.0 / self.bpm) * self.fps as f64).round().max(1.0) as u32
    }

    /// Texture DXT1 d'une image (un aplat de couleur par bloc 4×4).
    pub fn frame(&self, index: u32) -> Vec<u8> {
        let bw = self.width.div_ceil(4);
        let bh = self.height.div_ceil(4);
        let beats = index as f64 / self.fps as f64 * self.bpm / 60.0;
        let beat = beats.floor() as u32 % 4;
        let phase = beats.fract();
        let mut out = Vec::with_capacity(TexFormat::Bc1.data_len(self.width, self.height));
        for by in 0..bh {
            for bx in 0..bw {
                let u = (bx as f64 + 0.5) / bw as f64;
                let v = (by as f64 + 0.5) / bh as f64;
                let (r, g, b) = hue(u * 0.5 + v * 0.25 + beats / self.beats as f64);
                let mut c = (r * 0.35, g * 0.35, b * 0.35);
                // barre qui traverse l'écran pendant chaque temps
                if (u - phase).abs() < 0.03 {
                    c = (1.0, 1.0, 1.0);
                }
                // quatre cases du temps en cours
                if v < 0.18 && v > 0.06 {
                    let cell = (u * 4.0).floor() as u32;
                    let inside = (u * 4.0).fract();
                    if (0.15..0.85).contains(&inside) {
                        c = if cell == beat { (1.0, 0.55, 0.2) } else { (0.15, 0.15, 0.15) };
                    }
                }
                let col = rgb565(c.0, c.1, c.2);
                out.extend_from_slice(&col.to_le_bytes());
                out.extend_from_slice(&col.to_le_bytes());
                out.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
        out
    }

    /// Écrit le clip (QuickTime, piste « Hap1 »).
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let frames: Vec<Vec<u8>> = (0..self.frame_count()).map(|i| encode_simple(TexFormat::Bc1, &self.frame(i))).collect();
        let timescale = self.fps * 100;
        let delta = 100u32;
        let duration = frames.len() as u32 * delta;

        let mut file = Vec::new();
        atom(&mut file, b"ftyp", &[b"qt  ".as_slice(), &0x0200u32.to_be_bytes(), b"qt  "].concat());
        let mdat_start = file.len() as u64 + 8;
        let mut mdat = Vec::new();
        let mut offsets = Vec::new();
        for f in &frames {
            offsets.push(mdat_start + mdat.len() as u64);
            mdat.extend_from_slice(f);
        }
        atom(&mut file, b"mdat", &mdat);

        let mut stbl = Vec::new();
        let mut stsd = vec![0u8; 8];
        stsd[7] = 1;
        let mut entry = Vec::new();
        entry.extend_from_slice(&[0u8; 6]);
        entry.extend_from_slice(&1u16.to_be_bytes()); // référence de données
        entry.extend_from_slice(&[0u8; 4]); // version, révision
        entry.extend_from_slice(b"ARKL");
        entry.extend_from_slice(&[0u8; 8]); // qualités
        entry.extend_from_slice(&(self.width as u16).to_be_bytes());
        entry.extend_from_slice(&(self.height as u16).to_be_bytes());
        entry.extend_from_slice(&(72u32 << 16).to_be_bytes());
        entry.extend_from_slice(&(72u32 << 16).to_be_bytes());
        entry.extend_from_slice(&[0u8; 4]);
        entry.extend_from_slice(&1u16.to_be_bytes());
        let mut name = [0u8; 32];
        let label = b"Hap";
        name[0] = label.len() as u8;
        name[1..1 + label.len()].copy_from_slice(label);
        entry.extend_from_slice(&name);
        entry.extend_from_slice(&24u16.to_be_bytes());
        entry.extend_from_slice(&0xffffu16.to_be_bytes());
        atom(&mut stsd, b"Hap1", &entry);
        atom(&mut stbl, b"stsd", &stsd);
        atom(&mut stbl, b"stts", &[0u32, 1, frames.len() as u32, delta].iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<_>>());
        atom(&mut stbl, b"stsc", &[0u32, 1, 1, 1, 1].iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<_>>());
        let mut stsz: Vec<u8> = [0u32, 0, frames.len() as u32].iter().flat_map(|v| v.to_be_bytes()).collect();
        frames.iter().for_each(|f| stsz.extend_from_slice(&(f.len() as u32).to_be_bytes()));
        atom(&mut stbl, b"stsz", &stsz);
        let mut co64: Vec<u8> = [0u32, offsets.len() as u32].iter().flat_map(|v| v.to_be_bytes()).collect();
        offsets.iter().for_each(|o| co64.extend_from_slice(&o.to_be_bytes()));
        atom(&mut stbl, b"co64", &co64);

        let mut minf = Vec::new();
        atom(&mut minf, b"vmhd", &[0, 0, 0, 1, 0, 0x40, 0x80, 0, 0x80, 0, 0x80, 0]);
        let mut dref = vec![0, 0, 0, 0, 0, 0, 0, 1];
        atom(&mut dref, b"alis", &[0, 0, 0, 1]);
        let mut dinf = Vec::new();
        atom(&mut dinf, b"dref", &dref);
        atom(&mut minf, b"dinf", &dinf);
        atom(&mut minf, b"stbl", &stbl);

        let mut mdia = Vec::new();
        let mut mdhd = vec![0u8; 12];
        mdhd.extend_from_slice(&timescale.to_be_bytes());
        mdhd.extend_from_slice(&duration.to_be_bytes());
        mdhd.extend_from_slice(&[0, 0, 0, 0]);
        atom(&mut mdia, b"mdhd", &mdhd);
        let mut hdlr = vec![0u8; 4];
        hdlr.extend_from_slice(b"mhlrvide");
        hdlr.extend_from_slice(&[0u8; 12]);
        hdlr.push(0);
        atom(&mut mdia, b"hdlr", &hdlr);
        atom(&mut mdia, b"minf", &minf);

        let matrix: Vec<u8> = [0x10000u32, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000].iter().flat_map(|v| v.to_be_bytes()).collect();
        let mut tkhd = vec![0, 0, 0, 3];
        tkhd.extend_from_slice(&[0u8; 8]);
        tkhd.extend_from_slice(&1u32.to_be_bytes());
        tkhd.extend_from_slice(&[0u8; 4]);
        tkhd.extend_from_slice(&(duration / 100 * 6).to_be_bytes());
        tkhd.extend_from_slice(&[0u8; 16]);
        tkhd.extend_from_slice(&matrix);
        tkhd.extend_from_slice(&(self.width << 16).to_be_bytes());
        tkhd.extend_from_slice(&(self.height << 16).to_be_bytes());
        let mut trak = Vec::new();
        atom(&mut trak, b"tkhd", &tkhd);
        atom(&mut trak, b"mdia", &mdia);

        let mut mvhd = vec![0u8; 12];
        mvhd.extend_from_slice(&600u32.to_be_bytes());
        mvhd.extend_from_slice(&(duration / 100 * 6).to_be_bytes());
        mvhd.extend_from_slice(&0x10000u32.to_be_bytes());
        mvhd.extend_from_slice(&0x100u16.to_be_bytes());
        mvhd.extend_from_slice(&[0u8; 10]);
        mvhd.extend_from_slice(&matrix);
        mvhd.extend_from_slice(&[0u8; 24]);
        mvhd.extend_from_slice(&2u32.to_be_bytes());
        let mut moov = Vec::new();
        atom(&mut moov, b"mvhd", &mvhd);
        atom(&mut moov, b"trak", &trak);
        atom(&mut file, b"moov", &moov);

        std::fs::File::create(path)?.write_all(&file)
    }
}

fn atom(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{hap, mov};

    #[test]
    fn written_clip_reads_back() {
        let clip = TestClip { width: 64, height: 36, fps: 25, bpm: 120.0, beats: 4 };
        let dir = std::env::temp_dir().join(format!("arklight-live-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("clip.mov");
        clip.write(&path).unwrap();
        let track = mov::open(&path).unwrap();
        assert_eq!(&track.codec, b"Hap1");
        assert_eq!((track.width, track.height), (64, 36));
        assert_eq!(track.samples.len(), 50);
        assert!((track.fps - 25.0).abs() < 1e-6);
        // l'image 10 lue dans le fichier redonne la texture d'origine
        let bytes = std::fs::read(&path).unwrap();
        let (off, size) = track.samples[10];
        let mut out = Vec::new();
        let f = hap::decode(&bytes[off as usize..off as usize + size as usize], &mut out, &mut snap::raw::Decoder::new()).unwrap();
        assert_eq!(f, TexFormat::Bc1);
        assert_eq!(out, clip.frame(10));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
