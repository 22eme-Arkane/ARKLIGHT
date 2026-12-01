//! Écriture de vidéos HAP (format ouvert de Vidvox, celui de Resolume) : compression des images
//! en Hap Q (DXT5 en YCoCg mis à l'échelle, d'après « Real-Time YCoCg-DXT Compression » de
//! J.M.P. van Waveren et I. Castaño, 2007, la méthode d'origine de Hap Q) et fichier QuickTime
//! écrit au fil de l'eau (les images ne sont pas gardées en mémoire).
//!
//! Sert à « Générer un média optimisé » sans dépendre d'un FFmpeg qui sache écrire du HAP :
//! FFmpeg ne fait que décoder la source en images RVBA.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

/// Code de section HAP « texture DXT5 YCoCg mise à l'échelle » (Hap Q).
const HAPQ_FORMAT: u8 = 0x0f;

/// Texture Hap Q d'une image RVBA `w`×`h` (lignes de `w * 4` octets) : blocs de 4×4 points,
/// 16 octets par bloc, écrits dans `out` (remplacé). Les bords incomplets répètent le dernier
/// point. Le travail est réparti sur `threads` fils.
pub fn encode_hapq_texture(rgba: &[u8], w: u32, h: u32, threads: usize, out: &mut Vec<u8>) {
    let (bw, bh) = (w.div_ceil(4) as usize, h.div_ceil(4) as usize);
    out.clear();
    out.resize(bw * bh * 16, 0);
    if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
        return;
    }
    let threads = threads.clamp(1, 32).min(bh);
    let rows_per = bh.div_ceil(threads);
    std::thread::scope(|s| {
        for (k, part) in out.chunks_mut(rows_per * bw * 16).enumerate() {
            s.spawn(move || {
                for (r, row) in part.chunks_mut(bw * 16).enumerate() {
                    let by = k * rows_per + r;
                    for bx in 0..bw {
                        let block = read_block(rgba, w as usize, h as usize, bx, by);
                        encode_block(&block, &mut row[bx * 16..bx * 16 + 16]);
                    }
                }
            });
        }
    });
}

/// Les 16 points d'un bloc, en (Co, Cg, Y) sur 0..255.
fn read_block(rgba: &[u8], w: usize, h: usize, bx: usize, by: usize) -> [[i32; 3]; 16] {
    let mut out = [[0i32; 3]; 16];
    for (i, p) in out.iter_mut().enumerate() {
        let x = (bx * 4 + i % 4).min(w - 1);
        let y = (by * 4 + i / 4).min(h - 1);
        let at = (y * w + x) * 4;
        let (r, g, b) = (rgba[at] as i32, rgba[at + 1] as i32, rgba[at + 2] as i32);
        // YCoCg : Y = (R + 2G + B) / 4, Co = (R − B) / 2, Cg = (2G − R − B) / 4 (décalés de 128)
        let co = ((r - b + 1) >> 1) + 128;
        let cg = ((2 * g - r - b + 2) >> 2) + 128;
        let yy = (r + 2 * g + b + 2) >> 2;
        *p = [co.clamp(0, 255), cg.clamp(0, 255), yy.clamp(0, 255)];
    }
    out
}

/// Un bloc DXT5 : 8 octets pour Y (canal alpha), 8 pour Co / Cg (rouge / vert) et l'échelle (bleu).
fn encode_block(px: &[[i32; 3]; 16], out: &mut [u8]) {
    // ── échelle : Co / Cg proches de 128 sont multipliés (×2, ×4) pour garder de la précision
    let m = px.iter().map(|p| (p[0] - 128).abs().max((p[1] - 128).abs())).max().unwrap_or(0);
    let scale = if m <= 31 { 4 } else if m <= 63 { 2 } else { 1 };
    let mut c = [[0i32; 2]; 16];
    for (d, p) in c.iter_mut().zip(px) {
        *d = [((p[0] - 128) * scale + 128).clamp(0, 255), ((p[1] - 128) * scale + 128).clamp(0, 255)];
    }
    // ── Co / Cg : boîte englobante rentrée d'un seizième, diagonale selon la covariance
    let mut lo = [255i32; 2];
    let mut hi = [0i32; 2];
    for p in &c {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    for k in 0..2 {
        let inset = (hi[k] - lo[k]) >> 4;
        lo[k] += inset;
        hi[k] -= inset;
    }
    let mid = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2];
    let cov: i32 = c.iter().map(|p| (p[0] - mid[0]) * (p[1] - mid[1])).sum();
    if cov < 0 {
        std::mem::swap(&mut lo[1], &mut hi[1]);
    }
    let blue = (scale - 1) as u16; // 5 bits : (échelle − 1) × 8 sur 8 bits
    let q = |co: i32, cg: i32| ((co as u16 >> 3) << 11) | ((cg as u16 >> 2) << 5) | blue;
    let (c0, c1) = (q(hi[0], hi[1]), q(lo[0], lo[1]));
    // palette telle que la carte graphique la reconstruit
    let expand = |v: u16| [(((v >> 11) & 31) << 3 | ((v >> 11) & 31) >> 2) as i32, (((v >> 5) & 63) << 2 | ((v >> 5) & 63) >> 4) as i32];
    let (e0, e1) = (expand(c0), expand(c1));
    let palette = [e0, e1, [(2 * e0[0] + e1[0]) / 3, (2 * e0[1] + e1[1]) / 3], [(e0[0] + 2 * e1[0]) / 3, (e0[1] + 2 * e1[1]) / 3]];
    let mut color_bits = 0u32;
    for (i, p) in c.iter().enumerate() {
        let best = (0..4).min_by_key(|&k| (p[0] - palette[k][0]).pow(2) + (p[1] - palette[k][1]).pow(2)).unwrap_or(0);
        color_bits |= (best as u32) << (2 * i);
    }
    // ── Y : bloc alpha DXT5 à 8 valeurs (a0 > a1)
    let ylo = px.iter().map(|p| p[2]).min().unwrap_or(0);
    let yhi = px.iter().map(|p| p[2]).max().unwrap_or(0);
    let inset = (yhi - ylo) >> 5;
    let (a0, a1) = ((yhi - inset).clamp(0, 255), (ylo + inset).clamp(0, 255));
    let mut alpha_bits = 0u64;
    if a0 > a1 {
        let mut levels = [0i32; 8];
        levels[0] = a0;
        levels[1] = a1;
        for (k, l) in levels.iter_mut().enumerate().skip(2) {
            *l = ((8 - k as i32) * a0 + (k as i32 - 1) * a1) / 7;
        }
        for (i, p) in px.iter().enumerate() {
            let best = (0..8).min_by_key(|&k| (p[2] - levels[k]).abs()).unwrap_or(0);
            alpha_bits |= (best as u64) << (3 * i);
        }
    }
    out[0] = a0 as u8;
    out[1] = a1 as u8;
    out[2..8].copy_from_slice(&alpha_bits.to_le_bytes()[..6]);
    out[8..10].copy_from_slice(&c0.to_le_bytes());
    out[10..12].copy_from_slice(&c1.to_le_bytes());
    out[12..16].copy_from_slice(&color_bits.to_le_bytes());
}

/// Image HAP (une section, compressée par Snappy si c'est plus court) d'une texture.
pub fn hap_frame(format_code: u8, texture: &[u8]) -> Vec<u8> {
    let compressed = snap::raw::Encoder::new().compress_vec(texture).ok().filter(|c| c.len() < texture.len());
    let (kind, payload) = match &compressed {
        Some(c) => (0xb0 | format_code, c.as_slice()),
        None => (0xa0 | format_code, texture),
    };
    let mut out = Vec::with_capacity(payload.len() + 8);
    if payload.len() < 0x00ff_ffff {
        let n = payload.len() as u32;
        out.extend_from_slice(&[n as u8, (n >> 8) as u8, (n >> 16) as u8, kind]);
    } else {
        out.extend_from_slice(&[0, 0, 0, kind]);
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    }
    out.extend_from_slice(payload);
    out
}

/// Image Hap Q complète (texture compressée puis mise en section HAP).
pub fn hapq_frame(rgba: &[u8], w: u32, h: u32, threads: usize, texture: &mut Vec<u8>) -> Vec<u8> {
    encode_hapq_texture(rgba, w, h, threads, texture);
    hap_frame(HAPQ_FORMAT, texture)
}

/// Fichier QuickTime à une piste HAP, écrit image par image : les images vont directement dans
/// `mdat`, l'en-tête `moov` est ajouté à la fin par [`HapWriter::finish`].
pub struct HapWriter {
    file: BufWriter<File>,
    codec: [u8; 4],
    label: &'static str,
    width: u32,
    height: u32,
    /// unités de temps par seconde, et durée d'une image dans ces unités
    timescale: u32,
    delta: u32,
    mdat_header: u64,
    pos: u64,
    sizes: Vec<u32>,
    offsets: Vec<u64>,
}

impl HapWriter {
    /// Hap Q (« HapY »).
    pub fn create_hapq(path: &Path, width: u32, height: u32, fps: f64) -> std::io::Result<Self> {
        Self::create(path, *b"HapY", "Hap Q", width, height, fps)
    }

    pub fn create(path: &Path, codec: [u8; 4], label: &'static str, width: u32, height: u32, fps: f64) -> std::io::Result<Self> {
        let fps = if fps.is_finite() && fps > 0.0 { fps.min(1000.0) } else { 25.0 };
        // cadence exacte au millième (29,97 = 29970 / 1000)
        let (timescale, delta) = ((fps * 1000.0).round().max(1.0) as u32, 1000u32);
        let mut file = BufWriter::with_capacity(1 << 20, File::create(path)?);
        let mut ftyp = Vec::new();
        atom(&mut ftyp, b"ftyp", &[b"qt  ".as_slice(), &0x0200u32.to_be_bytes(), b"qt  "].concat());
        file.write_all(&ftyp)?;
        let mdat_header = ftyp.len() as u64;
        // mdat sur 64 bits (taille réécrite à la fin) : les longues vidéos dépassent 4 Go
        file.write_all(&1u32.to_be_bytes())?;
        file.write_all(b"mdat")?;
        file.write_all(&0u64.to_be_bytes())?;
        Ok(Self { file, codec, label, width, height, timescale, delta, mdat_header, pos: mdat_header + 16, sizes: Vec::new(), offsets: Vec::new() })
    }

    pub fn push(&mut self, frame: &[u8]) -> std::io::Result<()> {
        self.file.write_all(frame)?;
        self.offsets.push(self.pos);
        self.sizes.push(frame.len() as u32);
        self.pos += frame.len() as u64;
        Ok(())
    }

    pub fn frames(&self) -> usize {
        self.sizes.len()
    }

    /// Termine le fichier : taille de `mdat`, puis l'en-tête.
    pub fn finish(mut self) -> std::io::Result<()> {
        self.file.flush()?;
        let mdat_size = self.pos - self.mdat_header;
        {
            let f = self.file.get_mut();
            f.seek(SeekFrom::Start(self.mdat_header + 8))?;
            f.write_all(&mdat_size.to_be_bytes())?;
            f.seek(SeekFrom::Start(self.pos))?;
        }
        let moov = self.moov();
        self.file.write_all(&moov)?;
        self.file.flush()?;
        Ok(())
    }

    fn moov(&self) -> Vec<u8> {
        let n = self.sizes.len() as u32;
        let duration = (n as u64 * self.delta as u64).min(u32::MAX as u64) as u32;
        let mut stbl = Vec::new();
        let mut stsd = vec![0u8; 8];
        stsd[7] = 1;
        let mut entry = Vec::new();
        entry.extend_from_slice(&[0u8; 6]);
        entry.extend_from_slice(&1u16.to_be_bytes()); // référence de données
        entry.extend_from_slice(&[0u8; 4]); // version, révision
        entry.extend_from_slice(b"ARKL");
        entry.extend_from_slice(&[0u8; 8]); // qualités
        entry.extend_from_slice(&(self.width.min(65535) as u16).to_be_bytes());
        entry.extend_from_slice(&(self.height.min(65535) as u16).to_be_bytes());
        entry.extend_from_slice(&(72u32 << 16).to_be_bytes());
        entry.extend_from_slice(&(72u32 << 16).to_be_bytes());
        entry.extend_from_slice(&[0u8; 4]);
        entry.extend_from_slice(&1u16.to_be_bytes());
        let mut name = [0u8; 32];
        let label = &self.label.as_bytes()[..self.label.len().min(31)];
        name[0] = label.len() as u8;
        name[1..1 + label.len()].copy_from_slice(label);
        entry.extend_from_slice(&name);
        entry.extend_from_slice(&24u16.to_be_bytes());
        entry.extend_from_slice(&0xffffu16.to_be_bytes());
        atom(&mut stsd, &self.codec, &entry);
        atom(&mut stbl, b"stsd", &stsd);
        atom(&mut stbl, b"stts", &be32s(&[0, 1, n, self.delta]));
        atom(&mut stbl, b"stsc", &be32s(&[0, 1, 1, 1, 1]));
        let mut stsz = be32s(&[0, 0, n]);
        stsz.extend(self.sizes.iter().flat_map(|s| s.to_be_bytes()));
        atom(&mut stbl, b"stsz", &stsz);
        let mut co64 = be32s(&[0, n]);
        co64.extend(self.offsets.iter().flat_map(|o| o.to_be_bytes()));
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
        mdhd.extend_from_slice(&self.timescale.to_be_bytes());
        mdhd.extend_from_slice(&duration.to_be_bytes());
        mdhd.extend_from_slice(&[0, 0, 0, 0]);
        atom(&mut mdia, b"mdhd", &mdhd);
        let mut hdlr = vec![0u8; 4];
        hdlr.extend_from_slice(b"mhlrvide");
        hdlr.extend_from_slice(&[0u8; 12]);
        hdlr.push(0);
        atom(&mut mdia, b"hdlr", &hdlr);
        atom(&mut mdia, b"minf", &minf);

        // durée de la piste et du film en 1/600 s
        let movie = ((n as f64 * self.delta as f64 / self.timescale as f64) * 600.0).round().min(u32::MAX as f64) as u32;
        let matrix = be32s(&[0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000]);
        let mut tkhd = vec![0, 0, 0, 3];
        tkhd.extend_from_slice(&[0u8; 8]);
        tkhd.extend_from_slice(&1u32.to_be_bytes());
        tkhd.extend_from_slice(&[0u8; 4]);
        tkhd.extend_from_slice(&movie.to_be_bytes());
        tkhd.extend_from_slice(&[0u8; 16]);
        tkhd.extend_from_slice(&matrix);
        tkhd.extend_from_slice(&(self.width.min(65535) << 16).to_be_bytes());
        tkhd.extend_from_slice(&(self.height.min(65535) << 16).to_be_bytes());
        let mut trak = Vec::new();
        atom(&mut trak, b"tkhd", &tkhd);
        atom(&mut trak, b"mdia", &mdia);

        let mut mvhd = vec![0u8; 12];
        mvhd.extend_from_slice(&600u32.to_be_bytes());
        mvhd.extend_from_slice(&movie.to_be_bytes());
        mvhd.extend_from_slice(&0x10000u32.to_be_bytes());
        mvhd.extend_from_slice(&0x100u16.to_be_bytes());
        mvhd.extend_from_slice(&[0u8; 10]);
        mvhd.extend_from_slice(&matrix);
        mvhd.extend_from_slice(&[0u8; 24]);
        mvhd.extend_from_slice(&2u32.to_be_bytes());
        let mut body = Vec::new();
        atom(&mut body, b"mvhd", &mvhd);
        atom(&mut body, b"trak", &trak);
        let mut moov = Vec::new();
        atom(&mut moov, b"moov", &body);
        moov
    }
}

fn be32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}

fn atom(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Décodeur DXT5 + YCoCg mis à l'échelle (comme la carte graphique et le shader du moteur).
    fn decode_block(b: &[u8]) -> [[f64; 3]; 16] {
        let (a0, a1) = (b[0] as f64, b[1] as f64);
        let mut abits = [0u8; 8];
        abits[..6].copy_from_slice(&b[2..8]);
        let abits = u64::from_le_bytes(abits);
        let alpha = |k: u64| -> f64 {
            match k {
                0 => a0,
                1 => a1,
                k if a0 > a1 => ((8 - k) as f64 * a0 + (k - 1) as f64 * a1) / 7.0,
                k if k < 6 => ((6 - k) as f64 * a0 + (k - 1) as f64 * a1) / 5.0,
                6 => 0.0,
                _ => 255.0,
            }
        };
        let c0 = u16::from_le_bytes([b[8], b[9]]);
        let c1 = u16::from_le_bytes([b[10], b[11]]);
        let ex = |v: u16| [(((v >> 11) & 31) * 255) as f64 / 31.0, (((v >> 5) & 63) * 255) as f64 / 63.0, ((v & 31) * 255) as f64 / 31.0];
        let (e0, e1) = (ex(c0), ex(c1));
        let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
        let pal = |k: u32| -> [f64; 3] {
            let t = [0.0, 1.0, 1.0 / 3.0, 2.0 / 3.0][k as usize];
            [mix(e0[0], e1[0], t), mix(e0[1], e1[1], t), mix(e0[2], e1[2], t)]
        };
        let cbits = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
        let mut out = [[0f64; 3]; 16];
        for (i, o) in out.iter_mut().enumerate() {
            let c = pal((cbits >> (2 * i)) & 3);
            let y = alpha((abits >> (3 * i)) & 7) / 255.0;
            let s = (c[2] / 255.0) * (255.0 / 8.0) + 1.0;
            let co = (c[0] / 255.0 - 0.501_960_784) / s;
            let cg = (c[1] / 255.0 - 0.501_960_784) / s;
            *o = [(y + co - cg) * 255.0, (y + cg) * 255.0, (y - co - cg) * 255.0];
        }
        out
    }

    fn image(w: u32, h: u32) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                // dégradés doux, plus une zone de couleurs saturées
                let (r, g, b) = if x < w / 2 { (x * 255 / w, y * 255 / h, 128) } else { (230, 40 + (x % 7) * 3, 30 + y % 5) };
                v.extend_from_slice(&[r as u8, g as u8, b as u8, 255]);
            }
        }
        v
    }

    #[test]
    fn hapq_texture_decodes_close_to_the_image() {
        let (w, h) = (66u32, 38u32); // bords incomplets
        let rgba = image(w, h);
        let mut tex = Vec::new();
        encode_hapq_texture(&rgba, w, h, 3, &mut tex);
        assert_eq!(tex.len(), 17 * 10 * 16);
        let mut worst = 0f64;
        let mut total = 0f64;
        let mut n = 0f64;
        for by in 0..10usize {
            for bx in 0..17usize {
                let px = decode_block(&tex[(by * 17 + bx) * 16..][..16]);
                for (i, p) in px.iter().enumerate() {
                    let (x, y) = (bx * 4 + i % 4, by * 4 + i / 4);
                    if x >= w as usize || y >= h as usize {
                        continue;
                    }
                    let at = (y * w as usize + x) * 4;
                    for k in 0..3 {
                        let e = (p[k] - rgba[at + k] as f64).abs();
                        worst = worst.max(e);
                        total += e;
                        n += 1.0;
                    }
                }
            }
        }
        assert!(total / n < 4.0, "erreur moyenne {}", total / n);
        assert!(worst < 40.0, "pire erreur {worst}");
    }

    #[test]
    fn written_file_has_its_frames() {
        let dir = std::env::temp_dir().join(format!("arklight-hap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("essai_HAP.mov");
        let (w, h) = (32, 16);
        let rgba = image(w, h);
        let mut tex = Vec::new();
        let mut writer = HapWriter::create_hapq(&path, w, h, 29.97).unwrap();
        for _ in 0..12 {
            writer.push(&hapq_frame(&rgba, w, h, 2, &mut tex)).unwrap();
        }
        writer.finish().unwrap();
        let track = crate::mov::open(&path).unwrap();
        assert_eq!(&track.codec, b"HapY");
        assert_eq!((track.width, track.height, track.samples.len()), (32, 16, 12));
        assert!((track.fps - 29.97).abs() < 1e-3, "{}", track.fps);
        let bytes = std::fs::read(&path).unwrap();
        let (off, size) = track.samples[5];
        let frame = &bytes[off as usize..(off + size as u64) as usize];
        assert_eq!(frame[3] & 0x0f, HAPQ_FORMAT);
        let info = crate::probe(&path).unwrap();
        assert!(info.hap);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod bench {
    /// Vitesse de compression d'une image 1080p (`cargo test --release -p arklight-live-media -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn hapq_1080p_speed() {
        let (w, h) = (1920u32, 1080u32);
        let rgba: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
        let mut tex = Vec::new();
        for threads in [1, 4, 8] {
            let t = std::time::Instant::now();
            for _ in 0..5 {
                let _ = super::hapq_frame(&rgba, w, h, threads, &mut tex);
            }
            eprintln!("{threads} fil(s) : {:.1} ms / image", t.elapsed().as_secs_f64() * 200.0);
        }
    }
}
