//! Façade du mapping (retour du 13/12) : une image du lieu filmé (webcam branchée) ou une photo
//! prise depuis la place du vidéoprojecteur sert de fond à l'éditeur de sortie. On y choisit les
//! éléments du décor (fenêtres, portes, panneaux, colonnes…) d'un clic, ou on les fait repérer
//! tous d'un coup : chacun devient une surface de mapping posée dessus.
//!
//! Calage : les 4 coins de l'image projetée tels que la caméra les voit (on les pose sur la mire
//! de calage projetée). Une homographie ramène alors tout point de l'image de la caméra dans le
//! repère de la sortie. Sans calage, l'image de la caméra couvre toute la sortie.
//!
//! Repérage des éléments : image réduite en niveaux de gris, contours (Sobel) épaissis d'un
//! point, puis zones fermées par les contours (remplissage) ; une zone assez grande, assez pleine
//! et qui ne touche pas les bords de l'image est un élément, décrit par ses 4 coins extrêmes.
//! Tout se fait dans l'interface, à la demande : rien ne tourne pendant le show.

use arklight_live_protocol::mapping::homography;
use image::{RgbaImage, imageops};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Largeur de l'image analysée (points) : assez fine pour des fenêtres, assez petite pour être rapide.
const WORK_W: u32 = 320;

/// Un quadrilatère (haut gauche, haut droit, bas droit, bas gauche), coordonnées 0..1.
pub type Quad = [[f64; 2]; 4];

/// Calage par défaut : l'image de la caméra couvre toute la sortie.
pub const FULL: Quad = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

/// Zone fermée par les contours.
#[derive(Debug, Clone, Default)]
struct Region {
    count: usize,
    touches_border: bool,
    /// coins extrêmes : (score, x, y) pour haut gauche, haut droit, bas droit, bas gauche
    corners: [(f64, f64, f64); 4],
}

/// Image analysée : zones numérotées et leurs mesures.
pub struct Analysis {
    w: usize,
    h: usize,
    /// numéro de zone de chaque point (0 : contour)
    labels: Vec<u32>,
    regions: Vec<Region>,
}

impl Analysis {
    /// Sensibilité moyenne (essais).
    #[cfg(test)]
    pub fn new(img: &RgbaImage) -> Analysis {
        Analysis::with_sensitivity(img, 0.5)
    }

    /// `sensitivity` 0..1 : plus haute, plus de contours faibles comptent (plus d'éléments, plus
    /// petits) ; plus basse, seuls les bords francs comptent.
    ///
    /// Retour du 14/12 (webcam peu éclairée : éléments mal repérés, sélections au hasard) : le
    /// contraste de l'image est étiré (2 % – 98 % de chaque canal), le bruit adouci deux fois, le
    /// seuil des contours pris sur la répartition des bords de l'image, et les zones gardées sont
    /// plus pleines, moins fines et sans doublon.
    pub fn with_sensitivity(img: &RgbaImage, sensitivity: f64) -> Analysis {
        let (iw, ih) = img.dimensions();
        let (w, h) = if iw > WORK_W { (WORK_W, ((ih as f64 * WORK_W as f64 / iw.max(1) as f64).round() as u32).max(1)) } else { (iw.max(1), ih.max(1)) };
        let small = if (w, h) == (iw, ih) { img.clone() } else { imageops::resize(img, w, h, imageops::FilterType::Triangle) };
        let (w, h) = (w as usize, h as usize);
        let at = |v: &[f32], x: isize, y: isize| v[(y.clamp(0, h as isize - 1) as usize) * w + x.clamp(0, w as isize - 1) as usize];
        let blur = |v: &[f32]| -> Vec<f32> {
            let mut out = vec![0.0f32; w * h];
            for y in 0..h as isize {
                for x in 0..w as isize {
                    let mut s = 0.0;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            s += at(v, x + dx, y + dy);
                        }
                    }
                    out[y as usize * w + x as usize] = s / 9.0;
                }
            }
            out
        };
        // contours en couleur : Sobel sur chaque canal adouci, le plus fort des trois (une porte
        // brune sur un sol gris sombre a la même luminosité mais pas la même couleur)
        let mut mag = vec![0.0f32; w * h];
        for c in 0..3 {
            let mut chan: Vec<f32> = small.pixels().map(|p| p[c] as f32 / 255.0).collect();
            // contraste étiré : une image sombre ou terne garde des bords mesurables
            let mut sorted = chan.clone();
            sorted.sort_by(|a, b| a.total_cmp(b));
            let (lo, hi) = (sorted[sorted.len() * 2 / 100], sorted[(sorted.len() * 98 / 100).min(sorted.len() - 1)]);
            if hi - lo > 0.02 {
                for v in &mut chan {
                    *v = ((*v - lo) / (hi - lo)).clamp(0.0, 1.0);
                }
            }
            let soft = blur(&blur(&chan));
            for y in 0..h as isize {
                for x in 0..w as isize {
                    let gx = at(&soft, x + 1, y - 1) + 2.0 * at(&soft, x + 1, y) + at(&soft, x + 1, y + 1) - at(&soft, x - 1, y - 1) - 2.0 * at(&soft, x - 1, y) - at(&soft, x - 1, y + 1);
                    let gy = at(&soft, x - 1, y + 1) + 2.0 * at(&soft, x, y + 1) + at(&soft, x + 1, y + 1) - at(&soft, x - 1, y - 1) - 2.0 * at(&soft, x, y - 1) - at(&soft, x + 1, y - 1);
                    let m = &mut mag[y as usize * w + x as usize];
                    *m = m.max(gx.hypot(gy));
                }
            }
        }
        // seuil pris sur la répartition des bords : les 15 % les plus forts, borné (une image très
        // propre n'a presque que des zéros, une image bruitée beaucoup de petits bords), puis
        // réglé par la sensibilité (×1,5 à ×0,5)
        let mut sorted = mag.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let p85 = sorted[(sorted.len() * 85 / 100).min(sorted.len() - 1)];
        let threshold = p85.clamp(0.15, 0.4) * (1.5 - sensitivity.clamp(0.0, 1.0) as f32);
        // grains de bruit écartés : un bout de contour isolé de quelques points (image sombre
        // d'une webcam) n'est pas un bord ; les vrais bords sont de longs traits
        let mut raw: Vec<bool> = mag.iter().map(|m| *m >= threshold).collect();
        let min_len = (w.max(h) / 40).max(6);
        let mut seen = vec![false; w * h];
        let mut piece = Vec::new();
        let mut stack = Vec::new();
        for start in 0..w * h {
            if !raw[start] || seen[start] {
                continue;
            }
            piece.clear();
            seen[start] = true;
            stack.push(start);
            while let Some(i) = stack.pop() {
                piece.push(i);
                let (x, y) = ((i % w) as isize, (i / w) as isize);
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        let (nx, ny) = (x + dx, y + dy);
                        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                            let j = ny as usize * w + nx as usize;
                            if raw[j] && !seen[j] {
                                seen[j] = true;
                                stack.push(j);
                            }
                        }
                    }
                }
            }
            if piece.len() < min_len {
                for &i in &piece {
                    raw[i] = false;
                }
            }
        }
        // contours épaissis d'un point : les zones se ferment même si un trait a un trou
        let mut edge = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                if raw[y * w + x] {
                    for dy in -1isize..=1 {
                        for dx in -1isize..=1 {
                            let (nx, ny) = (x as isize + dx, y as isize + dy);
                            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                                edge[ny as usize * w + nx as usize] = true;
                            }
                        }
                    }
                }
            }
        }
        // zones : remplissage des points sans contour (voisins à 4)
        let mut labels = vec![0u32; w * h];
        let mut regions = vec![Region::default()];
        let mut stack = Vec::new();
        for start in 0..w * h {
            if edge[start] || labels[start] != 0 {
                continue;
            }
            let id = regions.len() as u32;
            let mut r = Region { corners: [(f64::MIN, 0.0, 0.0); 4], ..Default::default() };
            labels[start] = id;
            stack.push(start);
            while let Some(i) = stack.pop() {
                let (x, y) = (i % w, i / w);
                r.count += 1;
                r.touches_border |= x == 0 || y == 0 || x == w - 1 || y == h - 1;
                let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
                for (k, score) in [-fx - fy, fx - fy, fx + fy, fy - fx].into_iter().enumerate() {
                    if score > r.corners[k].0 {
                        r.corners[k] = (score, fx, fy);
                    }
                }
                let mut push = |j: usize| {
                    if !edge[j] && labels[j] == 0 {
                        labels[j] = id;
                        stack.push(j);
                    }
                };
                if x > 0 {
                    push(i - 1);
                }
                if x + 1 < w {
                    push(i + 1);
                }
                if y > 0 {
                    push(i - w);
                }
                if y + 1 < h {
                    push(i + w);
                }
            }
            regions.push(r);
        }
        Analysis { w, h, labels, regions }
    }

    /// Coins d'une zone (0..1), élargis de la bande mangée par les contours (adoucis puis épaissis).
    fn quad(&self, r: &Region) -> Quad {
        let grow = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let mut q = [[0.0; 2]; 4];
        for k in 0..4 {
            let (_, x, y) = r.corners[k];
            q[k] = [((x + grow[k][0] * 2.5) / self.w as f64).clamp(0.0, 1.0), ((y + grow[k][1] * 2.5) / self.h as f64).clamp(0.0, 1.0)];
        }
        q
    }

    /// Aire du quadrilatère d'une zone, en points de l'image analysée.
    fn quad_area(&self, r: &Region) -> f64 {
        let p: Vec<(f64, f64)> = r.corners.iter().map(|c| (c.1, c.2)).collect();
        let mut a = 0.0;
        for i in 0..4 {
            let (x0, y0) = p[i];
            let (x1, y1) = p[(i + 1) % 4];
            a += x0 * y1 - x1 * y0;
        }
        (a / 2.0).abs()
    }

    /// La zone ressemble-t-elle à un élément (fenêtre, porte, panneau) ? Assez grande mais pas le
    /// mur entier, pleine (presque un quadrilatère), pas un trait fin, loin du bord de l'image.
    fn plausible(&self, r: &Region) -> bool {
        let total = (self.w * self.h) as f64;
        let share = r.count as f64 / total;
        let area = self.quad_area(r).max(1.0);
        let xs = r.corners.iter().map(|c| c.1);
        let ys = r.corners.iter().map(|c| c.2);
        let width = xs.clone().fold(f64::MIN, f64::max) - xs.fold(f64::MAX, f64::min);
        let height = ys.clone().fold(f64::MIN, f64::max) - ys.fold(f64::MAX, f64::min);
        let thin = width.min(height) < 4.0 || width.max(height) > 12.0 * width.min(height).max(1.0);
        !r.touches_border && (0.003..=0.3).contains(&share) && r.count as f64 / area >= 0.78 && !thin
    }

    /// Éléments repérés (les plus grands d'abord, 24 au plus), sans doublon : une zone dont le
    /// centre tombe dans un élément déjà gardé n'est pas reprise.
    pub fn elements(&self) -> Vec<Quad> {
        let mut found: Vec<(usize, Quad)> = self.regions.iter().skip(1).filter(|r| self.plausible(r)).map(|r| (r.count, self.quad(r))).collect();
        found.sort_by(|a, b| b.0.cmp(&a.0));
        let mut kept: Vec<Quad> = Vec::new();
        for (_, q) in found {
            let c = [q.iter().map(|p| p[0]).sum::<f64>() / 4.0, q.iter().map(|p| p[1]).sum::<f64>() / 4.0];
            if kept.iter().any(|k| inside(k, c)) {
                continue;
            }
            kept.push(q);
            if kept.len() == 24 {
                break;
            }
        }
        kept
    }

    /// Élément sous le point (x, y) en 0..1 (baguette magique) : la zone qui le contient, ou la plus
    /// proche à quelques points près si l'on a cliqué sur un contour.
    pub fn element_at(&self, x: f64, y: f64) -> Option<Quad> {
        let (cx, cy) = ((x * self.w as f64) as isize, (y * self.h as f64) as isize);
        let label = (0..=4isize).find_map(|r| {
            (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).find_map(|(dx, dy)| {
                let (px, py) = (cx + dx, cy + dy);
                (px >= 0 && py >= 0 && (px as usize) < self.w && (py as usize) < self.h).then(|| self.labels[py as usize * self.w + px as usize]).filter(|l| *l != 0)
            })
        })?;
        let r = self.regions.get(label as usize)?;
        // le fond (zone qui touche le bord de l'image) n'est pas un élément
        (!r.touches_border && r.count >= 6).then(|| self.quad(r))
    }
}

/// Le point est-il dans le quadrilatère (convexe ou presque) ?
fn inside(q: &Quad, p: [f64; 2]) -> bool {
    let mut sign = 0.0f64;
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        let cross = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        if cross.abs() < 1e-12 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

/// Moyenne glissante des images de la webcam : le bruit d'une image peu éclairée s'efface, la
/// façade (immobile) reste. `avg` garde la moyenne en flottants.
pub fn accumulate(avg: &mut Vec<f32>, frame: &RgbaImage) -> RgbaImage {
    let raw = frame.as_raw();
    if avg.len() != raw.len() {
        *avg = raw.iter().map(|v| *v as f32).collect();
    } else {
        for (a, v) in avg.iter_mut().zip(raw) {
            *a = *a * 0.75 + *v as f32 * 0.25;
        }
    }
    let bytes: Vec<u8> = avg.iter().map(|v| v.round().clamp(0.0, 255.0) as u8).collect();
    RgbaImage::from_raw(frame.width(), frame.height(), bytes).unwrap_or_else(|| frame.clone())
}

/// Point (u, v) du carré unité envoyé par l'homographie `m`.
fn apply(m: &[f64; 9], u: f64, v: f64) -> [f64; 2] {
    let w = m[6] * u + m[7] * v + m[8];
    if w.abs() < 1e-12 {
        return [m[2], m[5]];
    }
    [(m[0] * u + m[1] * v + m[2]) / w, (m[3] * u + m[4] * v + m[5]) / w]
}

/// Inverse d'une matrice 3 × 3.
fn invert(m: &[f64; 9]) -> Option<[f64; 9]> {
    let [a, b, c, d, e, f, g, h, i] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = [e * i - f * h, c * h - b * i, b * f - c * e, f * g - d * i, a * i - c * g, c * d - a * f, d * h - e * g, b * g - a * h, a * e - b * d];
    Some(inv.map(|v| v / det))
}

/// Point de l'image de la caméra (0..1) ramené dans le repère de la sortie, d'après le calage.
pub fn camera_to_output(calib: &Quad, p: [f64; 2]) -> [f64; 2] {
    match homography(calib).and_then(|m| invert(&m)) {
        Some(inv) => apply(&inv, p[0], p[1]),
        None => p,
    }
}

/// Image de la caméra redressée dans le repère de la sortie (`w` × `h`) : ce que les surfaces
/// recouvrent vraiment une fois projetées.
pub fn warp_to_output(img: &RgbaImage, calib: &Quad, w: u32, h: u32) -> RgbaImage {
    let (iw, ih) = img.dimensions();
    let mut out = RgbaImage::new(w, h);
    let Some(m) = homography(calib) else { return imageops::resize(img, w, h, imageops::FilterType::Triangle) };
    if iw == 0 || ih == 0 {
        return out;
    }
    for y in 0..h {
        for x in 0..w {
            let [cx, cy] = apply(&m, (x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
            let (px, py) = ((cx * iw as f64).floor(), (cy * ih as f64).floor());
            if px >= 0.0 && py >= 0.0 && px < iw as f64 && py < ih as f64 {
                out.put_pixel(x, y, *img.get_pixel(px as u32, py as u32));
            }
        }
    }
    out
}

/// Quadrilatère vu par la caméra ramené dans le repère de la sortie.
pub fn quad_to_output(calib: &Quad, q: &Quad) -> Quad {
    q.map(|p| {
        let [x, y] = camera_to_output(calib, p);
        [x.clamp(-0.5, 1.5), y.clamp(-0.5, 1.5)]
    })
}

// ── webcam (FFmpeg, entrée DirectShow de Windows) ──────────────────────────────────────────

/// Taille des images lues sur la webcam.
pub const CAM_W: u32 = 640;
pub const CAM_H: u32 = 360;

/// Webcams branchées (noms DirectShow), lues dans la liste que donne FFmpeg.
pub fn cameras(exe: &Path) -> Vec<String> {
    let out = arklight_live_media::ffmpeg::command(exe).args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"]).stdin(Stdio::null()).output();
    let Ok(out) = out else { return Vec::new() };
    parse_cameras(&String::from_utf8_lossy(&out.stderr))
}

fn parse_cameras(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut video_section = false;
    for line in text.lines() {
        // FFmpeg récents : « "Nom" (video) » ; anciens : une section « DirectShow video devices »
        if line.contains("DirectShow video devices") {
            video_section = true;
            continue;
        }
        if line.contains("DirectShow audio devices") {
            video_section = false;
            continue;
        }
        if line.contains("Alternative name") {
            continue;
        }
        let quoted = line.split('"').nth(1).filter(|s| !s.is_empty());
        if let Some(name) = quoted
            && (line.contains("(video)") || (video_section && !line.contains("(audio)")))
            && !names.iter().any(|n| n == name)
        {
            names.push(name.to_string());
        }
    }
    names
}

/// Lecture d'une webcam en tâche de fond : 5 images par seconde, `CAM_W` × `CAM_H`.
pub struct Capture {
    stop: Arc<AtomicBool>,
}

impl Capture {
    /// Lance FFmpeg sur la webcam `name` ; chaque image lue part à `on_frame` (depuis le fil de
    /// lecture). `on_end` reçoit l'erreur si la webcam ne répond pas ou se débranche.
    pub fn start(exe: &Path, name: &str, on_frame: impl Fn(RgbaImage) + Send + 'static, on_end: impl FnOnce(String) + Send + 'static) -> Result<Capture, String> {
        let mut child: Child = arklight_live_media::ffmpeg::command(exe)
            .args(["-hide_banner", "-loglevel", "error", "-f", "dshow", "-i"])
            .arg(format!("video={name}"))
            .args(["-vf", &format!("scale={CAM_W}:{CAM_H},fps=5"), "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let mut stdout = child.stdout.take().ok_or("FFmpeg sans sortie")?;
        std::thread::Builder::new()
            .name("webcam".into())
            .spawn(move || {
                let mut buf = vec![0u8; (CAM_W * CAM_H * 4) as usize];
                let mut got_one = false;
                while !flag.load(Ordering::Acquire) {
                    if stdout.read_exact(&mut buf).is_err() {
                        break;
                    }
                    got_one = true;
                    if let Some(img) = RgbaImage::from_raw(CAM_W, CAM_H, buf.clone()) {
                        on_frame(img);
                    }
                }
                let _ = child.kill();
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = e.read_to_string(&mut err);
                }
                let _ = child.wait();
                if !flag.load(Ordering::Acquire) {
                    let first = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
                    on_end(if got_one { "webcam débranchée".into() } else if first.is_empty() { "la webcam ne répond pas".into() } else { first });
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Capture { stop })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// Façade d'essai : mur clair, deux fenêtres sombres et une porte.
    fn facade() -> RgbaImage {
        let mut img = RgbaImage::from_pixel(640, 360, Rgba([200, 190, 170, 255]));
        for (x0, y0, x1, y1) in [(80, 60, 200, 160), (440, 60, 560, 160), (280, 180, 360, 340)] {
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, Rgba([30, 40, 60, 255]));
                }
            }
        }
        img
    }

    #[test]
    fn finds_windows_and_door() {
        let found = Analysis::new(&facade()).elements();
        assert_eq!(found.len(), 3, "deux fenêtres et une porte : {found:?}");
        // la porte (la plus haute) : de 280/640 à 360/640 en x, de 180/360 à 340/360 en y
        let door = found.iter().find(|q| q[2][1] > 0.9).expect("porte");
        assert!((door[0][0] - 280.0 / 640.0).abs() < 0.02 && (door[2][0] - 360.0 / 640.0).abs() < 0.02, "{door:?}");
        assert!((door[0][1] - 0.5).abs() < 0.03 && (door[2][1] - 340.0 / 360.0).abs() < 0.03, "{door:?}");
    }

    /// Façade de `facade()` vue par une webcam dans la pénombre : quatre fois plus sombre, avec
    /// du bruit (suite pseudo-aléatoire fixe).
    fn dim_noisy(seed: u32) -> RgbaImage {
        let mut img = facade();
        let mut s = seed;
        for p in img.pixels_mut() {
            for c in 0..3 {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (s >> 24) as f32 / 255.0 * 24.0 - 12.0;
                p[c] = (p[c] as f32 * 0.25 + noise).clamp(0.0, 255.0) as u8;
            }
        }
        img
    }

    #[test]
    fn finds_elements_in_a_dim_noisy_webcam_picture() {
        // une seule image bruitée
        let found = Analysis::new(&dim_noisy(7)).elements();
        assert_eq!(found.len(), 3, "deux fenêtres et une porte, sans zone au hasard : {found:?}");
        // moyenne de quelques images : même résultat
        let mut avg = Vec::new();
        let mut img = facade();
        for seed in 1..6 {
            img = accumulate(&mut avg, &dim_noisy(seed));
        }
        assert_eq!(Analysis::new(&img).elements().len(), 3);
    }

    #[test]
    fn finds_a_door_as_dark_as_the_ground() {
        // mur clair posé sur un sol sombre, porte brune de même luminosité que le sol, au ras du mur
        let mut img = RgbaImage::from_pixel(640, 360, Rgba([40, 45, 60, 255]));
        for y in 40..330 {
            for x in 60..580 {
                img.put_pixel(x, y, Rgba([196, 180, 150, 255]));
            }
        }
        for y in 200..328 {
            for x in 280..360 {
                img.put_pixel(x, y, Rgba([90, 50, 35, 255]));
            }
        }
        let a = Analysis::new(&img);
        let door = a.element_at(320.0 / 640.0, 260.0 / 360.0).expect("porte");
        assert!((door[0][0] - 280.0 / 640.0).abs() < 0.02 && (door[2][1] - 328.0 / 360.0).abs() < 0.03, "{door:?}");
    }

    #[test]
    fn magic_wand_picks_the_clicked_window() {
        let a = Analysis::new(&facade());
        let q = a.element_at(500.0 / 640.0, 110.0 / 360.0).expect("fenêtre de droite");
        assert!((q[0][0] - 440.0 / 640.0).abs() < 0.02 && (q[1][0] - 560.0 / 640.0).abs() < 0.02, "{q:?}");
        assert!(a.element_at(5.0 / 640.0, 5.0 / 360.0).is_none(), "le mur entier n'est pas un élément");
    }

    #[test]
    fn calibration_maps_camera_to_output() {
        // la projection n'occupe que le centre de l'image de la caméra
        let calib: Quad = [[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]];
        let p = camera_to_output(&calib, [0.5, 0.5]);
        assert!((p[0] - 0.5).abs() < 1e-9 && (p[1] - 0.5).abs() < 1e-9);
        let p = camera_to_output(&calib, [0.25, 0.75]);
        assert!(p[0].abs() < 1e-9 && (p[1] - 1.0).abs() < 1e-9, "{p:?}");
        assert_eq!(camera_to_output(&FULL, [0.3, 0.6]), [0.3, 0.6]);
        let img = warp_to_output(&facade(), &FULL, 64, 36);
        assert_eq!(img.dimensions(), (64, 36));
    }

    #[test]
    fn camera_list_from_ffmpeg_text() {
        let new = "[dshow @ 0] \"Integrated Camera\" (video)\n[dshow @ 0]   Alternative name \"@device_pnp_x\"\n[dshow @ 0] \"Micro (Realtek)\" (audio)\n";
        assert_eq!(parse_cameras(new), vec!["Integrated Camera".to_string()]);
        let old = "[dshow @ 0] DirectShow video devices\n[dshow @ 0]  \"USB Cam\"\n[dshow @ 0] DirectShow audio devices\n[dshow @ 0]  \"Mic\"\n";
        assert_eq!(parse_cameras(old), vec!["USB Cam".to_string()]);
    }
}
