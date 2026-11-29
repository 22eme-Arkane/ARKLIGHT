//! Décodage des images HAP (format ouvert de Vidvox, utilisé par Resolume) : chaque image est
//! une texture compressée DXT/BC prête pour la carte graphique, éventuellement compressée par
//! Snappy, en un bloc ou en plusieurs morceaux. Le décodage ne fait que la décompression Snappy :
//! la carte graphique lit directement les blocs DXT.
//!
//! Référence : https://github.com/Vidvox/hap/blob/master/documentation/HapVideoDRAFT.md

/// Format de texture d'une image HAP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexFormat {
    /// Hap : DXT1 / BC1, RVB
    Bc1,
    /// Hap Alpha : DXT5 / BC3, RVBA
    Bc3,
    /// Hap Q : DXT5 / BC3 en YCoCg (converti en RVB par le shader)
    Bc3YCoCg,
    /// Hap R : BC7, RVBA
    Bc7,
    /// image RVBA non compressée (titres)
    Rgba8,
}

impl TexFormat {
    pub fn block_bytes(self) -> usize {
        match self {
            TexFormat::Bc1 => 8,
            _ => 16,
        }
    }

    /// Taille des données d'une image `w`×`h` (blocs de 4×4).
    pub fn data_len(self, w: u32, h: u32) -> usize {
        if self == TexFormat::Rgba8 {
            return w as usize * h as usize * 4;
        }
        (w.div_ceil(4) as usize) * (h.div_ceil(4) as usize) * self.block_bytes()
    }

    fn from_code(code: u8) -> Option<TexFormat> {
        match code & 0x0f {
            0x0b => Some(TexFormat::Bc1),
            0x0e => Some(TexFormat::Bc3),
            0x0f => Some(TexFormat::Bc3YCoCg),
            0x0c => Some(TexFormat::Bc7),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TexFormat::Bc1 => "Hap",
            TexFormat::Bc3 => "Hap Alpha",
            TexFormat::Bc3YCoCg => "Hap Q",
            TexFormat::Bc7 => "Hap R",
            TexFormat::Rgba8 => "Titre",
        }
    }
}

/// En-tête de section : (taille du contenu, type, taille de l'en-tête).
fn section(b: &[u8]) -> Result<(usize, u8, usize), String> {
    if b.len() < 4 {
        return Err("section HAP tronquée".into());
    }
    let size = b[0] as usize | (b[1] as usize) << 8 | (b[2] as usize) << 16;
    if size == 0 {
        if b.len() < 8 {
            return Err("section HAP tronquée".into());
        }
        let size = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
        Ok((size, b[3], 8))
    } else {
        Ok((size, b[3], 4))
    }
}

/// Contenu d'une section (borné au tampon).
fn body(b: &[u8]) -> Result<(u8, &[u8], &[u8]), String> {
    let (size, kind, header) = section(b)?;
    let end = header.checked_add(size).filter(|e| *e <= b.len()).ok_or("section HAP plus longue que l'image")?;
    Ok((kind, &b[header..end], &b[end..]))
}

/// Décode une image dans `out` (réutilisé d'une image à l'autre) ; renvoie son format.
pub fn decode(frame: &[u8], out: &mut Vec<u8>, decoder: &mut snap::raw::Decoder) -> Result<TexFormat, String> {
    let (kind, data, _) = body(frame)?;
    if kind == 0x0d {
        // plusieurs textures (Hap Q Alpha) : la première est l'image couleur
        return decode(data, out, decoder);
    }
    let format = TexFormat::from_code(kind).ok_or_else(|| format!("format HAP non pris en charge (0x{kind:02x})"))?;
    out.clear();
    match kind >> 4 {
        0x0a => out.extend_from_slice(data),
        0x0b => snappy(data, out, decoder)?,
        0x0c => chunks(data, out, decoder)?,
        c => return Err(format!("compression HAP inconnue (0x{c:x})")),
    }
    Ok(format)
}

fn snappy(data: &[u8], out: &mut Vec<u8>, decoder: &mut snap::raw::Decoder) -> Result<(), String> {
    let len = snap::raw::decompress_len(data).map_err(|e| format!("Snappy : {e}"))?;
    if len > 512 * 1024 * 1024 {
        return Err("image HAP démesurée".into());
    }
    let start = out.len();
    out.resize(start + len, 0);
    let n = decoder.decompress(data, &mut out[start..]).map_err(|e| format!("Snappy : {e}"))?;
    out.truncate(start + n);
    Ok(())
}

/// Image en plusieurs morceaux : table d'instructions, puis les morceaux.
fn chunks(data: &[u8], out: &mut Vec<u8>, decoder: &mut snap::raw::Decoder) -> Result<(), String> {
    let (kind, instructions, payload) = body(data)?;
    if kind != 0x01 {
        return Err("instructions de décodage HAP manquantes".into());
    }
    let mut compressors: &[u8] = &[];
    let mut sizes: Vec<usize> = Vec::new();
    let mut offsets: Option<Vec<usize>> = None;
    let mut rest = instructions;
    while !rest.is_empty() {
        let (k, d, r) = body(rest)?;
        let u32s = || d.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize).collect::<Vec<_>>();
        match k {
            0x02 => compressors = d,
            0x03 => sizes = u32s(),
            0x04 => offsets = Some(u32s()),
            _ => {}
        }
        rest = r;
    }
    if compressors.len() != sizes.len() {
        return Err("tables de morceaux HAP incohérentes".into());
    }
    let mut at = 0usize;
    for (i, (&comp, &size)) in compressors.iter().zip(&sizes).enumerate() {
        let start = offsets.as_ref().and_then(|o| o.get(i).copied()).unwrap_or(at);
        let chunk = start.checked_add(size).and_then(|end| payload.get(start..end)).ok_or("morceau HAP hors de l'image")?;
        match comp {
            0x0a => out.extend_from_slice(chunk),
            0x0b => snappy(chunk, out, decoder)?,
            c => return Err(format!("compression de morceau HAP inconnue (0x{c:02x})")),
        }
        at = start + size;
    }
    Ok(())
}

/// Format annoncé par le code de la piste (« Hap1 »…), pour l'affichage.
pub fn codec_format(codec: &[u8; 4]) -> Option<TexFormat> {
    match codec {
        b"Hap1" => Some(TexFormat::Bc1),
        b"Hap5" => Some(TexFormat::Bc3),
        b"HapY" | b"HapM" => Some(TexFormat::Bc3YCoCg),
        b"Hap7" => Some(TexFormat::Bc7),
        _ => None,
    }
}

/// Fabrique une image HAP (Snappy, en un bloc) : sert au clip de test et aux essais.
pub fn encode_simple(format: TexFormat, texture: &[u8]) -> Vec<u8> {
    let compressed = snap::raw::Encoder::new().compress_vec(texture).unwrap_or_else(|_| texture.to_vec());
    let (kind, payload) = if compressed.len() < texture.len() {
        (0xb0 | format_code(format), compressed)
    } else {
        (0xa0 | format_code(format), texture.to_vec())
    };
    let mut out = Vec::with_capacity(payload.len() + 8);
    if payload.len() < 0x00ff_ffff {
        let n = payload.len() as u32;
        out.extend_from_slice(&[n as u8, (n >> 8) as u8, (n >> 16) as u8, kind]);
    } else {
        out.extend_from_slice(&[0, 0, 0, kind]);
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    }
    out.extend_from_slice(&payload);
    out
}

fn format_code(f: TexFormat) -> u8 {
    match f {
        TexFormat::Bc1 => 0x0b,
        TexFormat::Bc3 => 0x0e,
        TexFormat::Bc3YCoCg => 0x0f,
        TexFormat::Bc7 => 0x0c,
        // pas de HAP pour les titres (jamais écrits en fichier)
        TexFormat::Rgba8 => 0x0c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_roundtrip() {
        let tex: Vec<u8> = (0..TexFormat::Bc1.data_len(64, 32)).map(|i| (i % 7) as u8).collect();
        let frame = encode_simple(TexFormat::Bc1, &tex);
        let mut out = Vec::new();
        let f = decode(&frame, &mut out, &mut snap::raw::Decoder::new()).unwrap();
        assert_eq!(f, TexFormat::Bc1);
        assert_eq!(out, tex);
    }

    #[test]
    fn chunked_frame() {
        // deux morceaux : un Snappy, un brut
        let a: Vec<u8> = vec![7; 64];
        let b: Vec<u8> = (0..64u8).collect();
        let ca = snap::raw::Encoder::new().compress_vec(&a).unwrap();
        let sec = |kind: u8, d: &[u8]| {
            let n = d.len();
            let mut v = vec![n as u8, (n >> 8) as u8, (n >> 16) as u8, kind];
            v.extend_from_slice(d);
            v
        };
        let mut sizes = Vec::new();
        sizes.extend_from_slice(&(ca.len() as u32).to_le_bytes());
        sizes.extend_from_slice(&(b.len() as u32).to_le_bytes());
        let mut instr = sec(0x02, &[0x0b, 0x0a]);
        instr.extend(sec(0x03, &sizes));
        let mut inner = sec(0x01, &instr);
        inner.extend_from_slice(&ca);
        inner.extend_from_slice(&b);
        let frame = sec(0xce, &inner);
        let mut out = Vec::new();
        let f = decode(&frame, &mut out, &mut snap::raw::Decoder::new()).unwrap();
        assert_eq!(f, TexFormat::Bc3);
        assert_eq!(&out[..64], &a[..]);
        assert_eq!(&out[64..], &b[..]);
    }

    #[test]
    fn garbage_is_an_error() {
        let mut out = Vec::new();
        let mut d = snap::raw::Decoder::new();
        assert!(decode(&[], &mut out, &mut d).is_err());
        assert!(decode(&[0xff, 0xff, 0x00, 0xbb, 1, 2], &mut out, &mut d).is_err());
        assert!(decode(&[2, 0, 0, 0x33, 1, 2], &mut out, &mut d).is_err());
    }
}
