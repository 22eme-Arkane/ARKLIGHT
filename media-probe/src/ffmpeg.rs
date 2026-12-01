//! FFmpeg : lecture de presque tous les formats vidéo et d'images, décodés en images RVBA dans
//! un tube (comme la lecture vidéo d'ArtCraft). Sert au moteur (lecture directe des médias pas
//! encore en HAP) et à l'interface (conversion en HAP Q, infos des médias).
//!
//! ArkLight emporte son FFmpeg (dossier « ffmpeg » à côté du programme). À défaut, on prend
//! celui de la machine : winget, PATH, C:\ffmpeg, celui de PANDORA… y compris après une
//! installation faite pendant que le programme tourne (son PATH à lui n'est alors pas à jour).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Mutex;

pub const EXE: &str = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };

/// Extensions des vidéos lues (par FFmpeg quand elles ne sont pas en HAP).
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mov", "mp4", "m4v", "mkv", "webm", "avi", "wmv", "asf", "mpg", "mpeg", "m2v", "m2ts", "mts", "ts", "mxf", "flv", "f4v", "ogv", "3gp", "3g2", "dv", "vob", "y4m", "gif",
];
/// Extensions des images fixes.
pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp", "tga", "dds", "exr", "hdr", "jp2", "psd", "qoi"];

/// Média que l'on sait lire (vidéo ou image), d'après son extension.
pub fn is_media(path: &Path) -> bool {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.as_str()) || IMAGE_EXTENSIONS.contains(&e.as_str()))
}

/// Image fixe, d'après son extension.
pub fn is_image(path: &Path) -> bool {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.as_str()))
}

/// Dossiers où FFmpeg se trouve, dans l'ordre où on les essaie : d'abord celui d'ArkLight.
pub fn candidates(path_var: Option<std::ffi::OsString>, local_app_data: Option<PathBuf>, exe_dir: Option<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("ARKLIGHT_FFMPEG") {
        out.push(PathBuf::from(p));
    }
    if let Some(dir) = exe_dir {
        // installé : …\ArkLight\ffmpeg\ffmpeg.exe ; essais : target\debug → tools\ffmpeg du dépôt
        out.push(dir.join("ffmpeg").join(EXE));
        out.push(dir.join(EXE));
        if let Some(root) = dir.parent().and_then(Path::parent) {
            out.push(root.join("tools").join("ffmpeg").join(EXE));
        }
    }
    if let Some(paths) = path_var {
        out.extend(std::env::split_paths(&paths).map(|d| d.join(EXE)));
    }
    if let Some(local) = local_app_data {
        let winget = local.join("Microsoft").join("WinGet");
        out.push(winget.join("Links").join(EXE));
        // paquets winget : …\Packages\Gyan.FFmpeg_…\ffmpeg-7.1-full_build\bin\ffmpeg.exe
        if let Ok(packages) = std::fs::read_dir(winget.join("Packages")) {
            for p in packages.flatten().filter(|p| p.file_name().to_string_lossy().to_lowercase().contains("ffmpeg")) {
                out.push(p.path().join("bin").join(EXE));
                if let Ok(inner) = std::fs::read_dir(p.path()) {
                    out.extend(inner.flatten().map(|d| d.path().join("bin").join(EXE)));
                }
            }
        }
    }
    out.push(PathBuf::from(r"C:\ffmpeg\bin").join(EXE));
    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    out.push(program_files.join("ffmpeg").join("bin").join(EXE));
    // FFmpeg fourni avec PANDORA (même auteur)
    out.push(program_files.join("PANDORA").join("_internal").join(EXE));
    out
}

/// Premier FFmpeg trouvé sur le disque (celui d'ArkLight s'il est là).
pub fn find() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    candidates(std::env::var_os("PATH"), std::env::var_os("LOCALAPPDATA").map(PathBuf::from), exe_dir).into_iter().find(|p| p.is_file())
}

/// FFmpeg sans fenêtre de console.
pub fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Ce que FFmpeg dit d'un média.
#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    /// nom du format (« h264 », « prores »…)
    pub codec: String,
    /// taille affichée (rotation des vidéos de téléphone comprise)
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// durée en secondes (0 pour une image)
    pub duration: f64,
    /// image fixe (une seule image)
    pub still: bool,
}

impl Probe {
    /// Nombre d'images de la vidéo.
    pub fn frames(&self) -> u32 {
        if self.still { 1 } else { (self.duration * self.fps).round().clamp(1.0, 10_000_000.0) as u32 }
    }
}

/// Lit les infos d'un média (`ffmpeg -i`, sans décoder).
pub fn probe(exe: &Path, path: &Path) -> Result<Probe, String> {
    let o = command(exe).args(["-hide_banner", "-nostdin", "-i"]).arg(path).stdin(Stdio::null()).output().map_err(|e| format!("FFmpeg : {e}"))?;
    let text = String::from_utf8_lossy(&o.stderr);
    parse_probe(&text, is_image(path))
}

/// Analyse la sortie de `ffmpeg -i` : durée, puis la première piste vidéo.
pub fn parse_probe(text: &str, image_ext: bool) -> Result<Probe, String> {
    let video = text.lines().find(|l| l.trim_start().starts_with("Stream #") && l.contains(": Video:")).ok_or_else(|| {
        let last = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("");
        if last.is_empty() { "aucune image dans ce fichier".to_string() } else { format!("illisible : {last}") }
    })?;
    let after = video.split(": Video:").nth(1).unwrap_or("").trim();
    let codec = after.split([' ', ',']).next().unwrap_or("").to_string();
    let mut size = None;
    let mut fps = None;
    let mut tbr = None;
    for part in after.split(',') {
        let token = part.split_whitespace().next().unwrap_or("");
        if size.is_none()
            && let Some((a, b)) = token.split_once('x')
            && !token.starts_with("0x")
            && let (Ok(w), Ok(h)) = (a.parse::<u32>(), b.parse::<u32>())
            && w > 0
            && h > 0
        {
            size = Some((w, h));
        }
        let rate = |unit: &str| part.trim().strip_suffix(unit).map(str::trim).and_then(parse_rate);
        if fps.is_none() {
            fps = rate(" fps");
        }
        if tbr.is_none() {
            tbr = rate(" tbr");
        }
    }
    let (mut w, mut h) = size.ok_or("taille d'image inconnue")?;
    // vidéos de téléphone tournées d'un quart de tour : FFmpeg les redresse en décodant
    let rotated = text.lines().any(|l| {
        let l = l.trim();
        let deg = l.strip_prefix("rotate").and_then(|r| r.trim_start().strip_prefix(':')).map(str::trim).and_then(|v| v.parse::<f64>().ok()).or_else(|| {
            l.split("rotation of ").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|v| v.parse::<f64>().ok())
        });
        deg.is_some_and(|d| ((d.abs() / 90.0).round() as i64) % 2 == 1)
    });
    if rotated {
        std::mem::swap(&mut w, &mut h);
    }
    let duration = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("Duration:"))
        .and_then(|d| d.split(',').next())
        .and_then(|d| {
            let mut it = d.trim().split(':');
            let (hh, mm, ss) = (it.next()?.parse::<f64>().ok()?, it.next()?.parse::<f64>().ok()?, it.next()?.parse::<f64>().ok()?);
            Some(hh * 3600.0 + mm * 60.0 + ss)
        })
        .unwrap_or(0.0);
    let fps = fps.or(tbr).filter(|f| *f > 0.0 && *f <= 1000.0).unwrap_or(25.0);
    let demuxer = text.lines().find_map(|l| l.trim().strip_prefix("Input #0, ")).and_then(|l| l.split(" from ").next()).unwrap_or("");
    let still = image_ext && !demuxer.contains("gif") || demuxer.ends_with("_pipe") || demuxer == "image2" || duration * fps < 1.5;
    Ok(Probe { codec, width: w, height: h, fps, duration: if still { 0.0 } else { duration }, still })
}

/// « 29.97 », « 30k », « 1k »…
fn parse_rate(s: &str) -> Option<f64> {
    match s.strip_suffix('k') {
        Some(k) => k.parse::<f64>().ok().map(|v| v * 1000.0),
        None => s.parse().ok(),
    }
}

/// Infos lues par FFmpeg, gardées pour ne pas relancer FFmpeg à chaque affichage (clé : chemin,
/// taille et date du fichier).
pub fn probe_cached(path: &Path) -> Result<Probe, String> {
    type Cache = Mutex<Vec<(PathBuf, u64, Option<std::time::SystemTime>, Result<Probe, String>)>>;
    static CACHE: Cache = Mutex::new(Vec::new());
    let meta = std::fs::metadata(path).map_err(|e| format!("fichier introuvable : {e}"))?;
    let (len, modified) = (meta.len(), meta.modified().ok());
    let cache = |c: &mut Vec<_>| c.iter().find(|(p, l, m, _)| p == path && *l == len && *m == modified).map(|e: &(PathBuf, u64, Option<std::time::SystemTime>, Result<Probe, String>)| e.3.clone());
    if let Some(r) = cache(&mut CACHE.lock().unwrap_or_else(|e| e.into_inner())) {
        return r;
    }
    let result = match find() {
        Some(exe) => probe(&exe, path),
        None => Err("FFmpeg introuvable (il lit les vidéos qui ne sont pas en HAP)".into()),
    };
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.retain(|(p, ..)| p != path);
    if c.len() > 512 {
        drop(c.remove(0));
    }
    c.push((path.to_path_buf(), len, modified, result.clone()));
    result
}

/// Taille de décodage : la taille du média, ramenée dans `max` s'il la dépasse (jamais
/// agrandie ; tailles paires quand elle est réduite).
pub fn fit(width: u32, height: u32, max: [u32; 2]) -> (u32, u32) {
    let (w, h) = (width.max(1), height.max(1));
    let k = (max[0].max(2) as f64 / w as f64).min(max[1].max(2) as f64 / h as f64);
    if k >= 1.0 {
        return (w, h);
    }
    let even = |v: u32| (((v as f64 * k) / 2.0).round() as u32).max(1) * 2;
    (even(w), even(h))
}

/// FFmpeg qui décode un média en images RVBA (`width`×`height`), à partir de l'image `start`.
pub struct RgbaPipe {
    child: Child,
    out: ChildStdout,
    pub width: u32,
    pub height: u32,
    /// numéro de la prochaine image lue
    pub next: u32,
}

impl RgbaPipe {
    /// `fps` : cadence de sortie (les vidéos à cadence variable sont ramenées à celle-là) ;
    /// `low_priority` : conversion en tâche de fond (le moteur garde la main).
    pub fn spawn(exe: &Path, path: &Path, probe: &Probe, start: u32, width: u32, height: u32, low_priority: bool) -> Result<Self, String> {
        let mut cmd = command(exe);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
        if !probe.still && start > 0 {
            cmd.arg("-ss").arg(format!("{:.4}", start as f64 / probe.fps));
        }
        cmd.arg("-i").arg(path).args(["-an", "-sn", "-dn"]);
        let filter = if probe.still {
            format!("scale={width}:{height}:flags=bicubic,format=rgba")
        } else {
            format!("fps={},scale={width}:{height}:flags=bicubic,format=rgba", probe.fps)
        };
        cmd.arg("-vf").arg(filter);
        if probe.still {
            cmd.args(["-frames:v", "1"]);
        }
        cmd.args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        if low_priority {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000 | 0x0000_4000); // sans console, BELOW_NORMAL_PRIORITY_CLASS
        }
        #[cfg(not(windows))]
        let _ = low_priority;
        let mut child = cmd.spawn().map_err(|e| format!("FFmpeg : {e}"))?;
        let out = child.stdout.take().ok_or("FFmpeg : pas de sortie")?;
        Ok(Self { child, out, width, height, next: start })
    }

    pub fn frame_len(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }

    /// Lit l'image suivante dans `buf` (redimensionné) ; faux à la fin du média.
    pub fn read(&mut self, buf: &mut Vec<u8>) -> Result<bool, String> {
        let len = self.frame_len();
        buf.resize(len, 0);
        let mut got = 0;
        while got < len {
            match self.out.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(format!("FFmpeg : {e}")),
            }
        }
        if got < len {
            return Ok(false);
        }
        self.next += 1;
        Ok(true)
    }
}

impl Drop for RgbaPipe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Plus grande taille d'un média optimisé (au-delà, il est réduit).
pub const OPTIMIZED_MAX: [u32; 2] = [4096, 4096];

/// Convertit `src` en Hap Q dans `out` (écrit d'abord à côté, en « .part », puis renommé : le
/// moteur ne voit jamais un fichier à moitié écrit). `progress` reçoit l'avancement (0..1) et
/// rend faux pour annuler.
pub fn convert_to_hapq(exe: &Path, src: &Path, out: &Path, mut progress: impl FnMut(f32) -> bool) -> Result<(), String> {
    let info = probe(exe, src)?;
    let (w, h) = fit(info.width, info.height, OPTIMIZED_MAX);
    let total = info.frames();
    let part = out.with_extension("mov.part");
    let result = (|| {
        let mut pipe = RgbaPipe::spawn(exe, src, &info, 0, w, h, true)?;
        let mut writer = crate::hap::HapWriter::create_hapq(&part, w, h, info.fps).map_err(|e| format!("écriture de {} : {e}", part.display()))?;
        let threads = std::thread::available_parallelism().map(|n| n.get() / 2).unwrap_or(2).max(1);
        let (mut rgba, mut tex) = (Vec::new(), Vec::new());
        while pipe.read(&mut rgba)? {
            let frame = crate::hap::hapq_frame(&rgba, w, h, threads, &mut tex);
            writer.push(&frame).map_err(|e| format!("écriture : {e}"))?;
            if !progress((writer.frames() as f32 / total.max(1) as f32).min(1.0)) {
                return Err("annulé".to_string());
            }
        }
        if writer.frames() == 0 {
            return Err("FFmpeg n'a rendu aucune image".to_string());
        }
        writer.finish().map_err(|e| format!("écriture : {e}"))
    })();
    match result {
        Ok(()) => std::fs::rename(&part, out).map_err(|e| format!("renommage en {} : {e}", out.display())),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H264: &str = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'C:\\rush.mp4':
  Metadata:
    major_brand     : isom
  Duration: 00:00:10.01, start: 0.000000, bitrate: 5012 kb/s
  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 1920x1080 [SAR 1:1 DAR 16:9], 4997 kb/s, 29.97 fps, 29.97 tbr, 30k tbn (default)
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 128 kb/s (default)
At least one output file must be specified";

    const PHONE: &str = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'IMG_0001.MOV':
  Duration: 00:00:04.50, start: 0.000000, bitrate: 8000 kb/s
  Stream #0:0[0x1](und): Video: hevc (Main) (hvc1 / 0x31637668), yuv420p(tv, bt709), 1920x1080, 7900 kb/s, 30 fps, 30 tbr, 600 tbn (default)
      Side data:
        displaymatrix: rotation of -90.00 degrees";

    const PNG: &str = "Input #0, png_pipe, from 'logo.png':
  Duration: N/A, bitrate: N/A
  Stream #0:0: Video: png, rgba(pc, gbr/unknown/unknown), 800x600, 25 fps, 25 tbr, 25 tbn";

    #[test]
    fn reads_what_ffmpeg_says() {
        let p = parse_probe(H264, false).unwrap();
        assert_eq!((p.codec.as_str(), p.width, p.height, p.still), ("h264", 1920, 1080, false));
        assert!((p.fps - 29.97).abs() < 1e-9 && (p.duration - 10.01).abs() < 1e-9);
        assert_eq!(p.frames(), 300);
        let phone = parse_probe(PHONE, false).unwrap();
        assert_eq!((phone.codec.as_str(), phone.width, phone.height), ("hevc", 1080, 1920), "redressée");
        let png = parse_probe(PNG, true).unwrap();
        assert!(png.still && png.frames() == 1 && png.width == 800);
        assert!(parse_probe("C:\\x.txt: Invalid data found when processing input", false).unwrap_err().contains("Invalid data"));
    }

    #[test]
    fn decoding_size_fits_the_canvas() {
        assert_eq!(fit(3840, 2160, [1920, 1080]), (1920, 1080));
        assert_eq!(fit(1280, 720, [1920, 1080]), (1280, 720), "jamais agrandie");
        assert_eq!(fit(1080, 1920, [1920, 1080]), (608, 1080));
        assert_eq!(fit(1366, 767, [4096, 4096]), (1366, 767), "taille gardée");
    }

    #[test]
    fn arklight_ffmpeg_comes_first() {
        let dir = PathBuf::from(r"C:\Programmes\ArkLight");
        let c = candidates(None, None, Some(dir.clone()));
        assert_eq!(c.first().filter(|_| std::env::var_os("ARKLIGHT_FFMPEG").is_none()), Some(&dir.join("ffmpeg").join(EXE)));
        assert!(c.iter().any(|p| p.to_string_lossy().contains("PANDORA")));
        assert!(is_media(Path::new("a.MKV")) && is_media(Path::new("b.png")) && is_image(Path::new("b.JPG")) && !is_media(Path::new("c.txt")));
    }

    #[test]
    fn finds_ffmpeg_installed_by_winget_after_launch() {
        // PATH sans FFmpeg (celui hérité au lancement), mais un paquet winget installé depuis
        let dir = std::env::temp_dir().join(format!("arklight-ffmpeg-{}", std::process::id()));
        let bin = dir.join("Microsoft").join("WinGet").join("Packages").join("Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe").join("ffmpeg-7.1-full_build").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(EXE), b"").unwrap();
        let empty_path = Some(std::ffi::OsString::from(dir.join("rien").as_os_str()));
        let found = candidates(empty_path, Some(dir.clone()), None).into_iter().find(|p| p.is_file() && p.starts_with(&dir));
        assert_eq!(found, Some(bin.join(EXE)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Avec un vrai FFmpeg (s'il y en a un) : une vidéo fabriquée par FFmpeg est convertie en
    /// Hap Q, et le fichier obtenu se relit.
    #[test]
    fn converts_a_real_video_when_ffmpeg_is_here() {
        let Some(exe) = find() else {
            eprintln!("pas de FFmpeg : essai sauté");
            return;
        };
        let dir = std::env::temp_dir().join(format!("arklight-conv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("mire.avi");
        let made = command(&exe)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=25", "-t", "2", "-c:v", "mpeg4"])
            .arg(&src)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(made, "FFmpeg fabrique la vidéo d'essai");
        let info = probe(&exe, &src).unwrap();
        assert_eq!((info.width, info.height, info.frames()), (160, 90, 50));
        let out = dir.join("mire_HAP.mov");
        let mut steps = 0;
        convert_to_hapq(&exe, &src, &out, |_| {
            steps += 1;
            true
        })
        .unwrap();
        assert_eq!(steps, 50);
        let track = crate::mov::open(&out).unwrap();
        assert_eq!((&track.codec, track.width, track.height, track.samples.len()), (b"HapY", 160, 90, 50));
        assert!(!out.with_extension("mov.part").exists());
        // lecture en tube à partir de l'image 25
        let mut pipe = RgbaPipe::spawn(&exe, &src, &info, 25, 80, 44, false).unwrap();
        let mut buf = Vec::new();
        let mut n = 0;
        while pipe.read(&mut buf).unwrap() {
            n += 1;
        }
        assert_eq!((n, pipe.next), (25, 50));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
