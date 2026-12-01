//! Lecture directe des médias qui ne sont pas en HAP (H.264, HEVC, ProRes, VP9, images…) :
//! FFmpeg les décode en images RVBA dans un tube, dans un fil à part pour chaque clip, pendant
//! que le média optimisé (HAP) se prépare en tâche de fond.
//!
//! Le lecteur (`video::reader`) dit à chaque tour quelles images manquent ; le fil du clip lit
//! le tube en avançant, ne relance FFmpeg (avec `-ss`) que pour un saut, prépare à l'avance le
//! retour au début (boucle) et arrête FFmpeg quand le clip n'est plus demandé. Image pas prête :
//! la dernière reste à l'écran.

use super::{Clip, Frame, hap::TexFormat};
use crate::shared::lock;
use arklight_live_media::ffmpeg::{Probe, RgbaPipe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

/// FFmpeg arrêté quand le clip n'a rien demandé depuis ce temps.
const IDLE_STOP: Duration = Duration::from_secs(3);

pub struct Stream {
    pub exe: PathBuf,
    /// média lu
    pub path: PathBuf,
    pub probe: Probe,
    /// taille des images décodées (ramenée au canvas)
    pub width: u32,
    pub height: u32,
    /// images manquantes, de la plus urgente à la plus lointaine
    want: Mutex<Vec<u32>>,
    wake: Condvar,
    started: AtomicBool,
    /// dernier problème (FFmpeg qui ne démarre pas…), relevé par le lecteur
    error: Mutex<String>,
}

impl Stream {
    pub fn new(exe: PathBuf, path: PathBuf, probe: Probe, width: u32, height: u32) -> Self {
        Self { exe, path, probe, width, height, want: Mutex::new(Vec::new()), wake: Condvar::new(), started: AtomicBool::new(false), error: Mutex::new(String::new()) }
    }

    /// Images manquantes du clip (appelé à chaque tour du lecteur) ; le fil du clip démarre à la
    /// première demande.
    pub fn request(&self, clip: &Arc<Clip>, missing: &[u32]) {
        {
            let mut w = lock(&self.want);
            if w.as_slice() == missing {
                return;
            }
            w.clear();
            w.extend_from_slice(missing);
        }
        if missing.is_empty() {
            return;
        }
        if !self.started.swap(true, Ordering::AcqRel) {
            let weak = Arc::downgrade(clip);
            let name = clip.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if std::thread::Builder::new().name(format!("FFmpeg {name}")).spawn(move || worker(weak)).is_err() {
                self.started.store(false, Ordering::Release);
            }
        }
        self.wake.notify_one();
    }

    pub fn take_error(&self) -> Option<String> {
        let mut e = lock(&self.error);
        (!e.is_empty()).then(|| std::mem::take(&mut *e))
    }

    fn spawn(&self, start: u32) -> Result<RgbaPipe, String> {
        RgbaPipe::spawn(&self.exe, &self.path, &self.probe, start, self.width, self.height, false)
    }
}

/// Fil d'un clip lu par FFmpeg.
fn worker(weak: Weak<Clip>) {
    crate::priority::raise_thread(crate::priority::Level::AboveNormal);
    let mut cur: Option<RgbaPipe> = None;
    // FFmpeg relancé d'avance au début du média, pour la boucle
    let mut spare: Option<RgbaPipe> = None;
    let mut want: Vec<u32> = Vec::new();
    let mut last: Option<Arc<Frame>> = None;
    // fin réelle du média, si FFmpeg rend moins d'images qu'annoncé
    let mut end: Option<u32> = None;
    let mut idle_since = Instant::now();
    let mut failures = 0u32;
    loop {
        let Some(clip) = weak.upgrade() else { return };
        let Some(s) = clip.stream.as_ref() else { return };
        {
            let mut w = lock(&s.want);
            if w.is_empty() {
                w = s.wake.wait_timeout(w, Duration::from_millis(100)).map(|(g, _)| g).unwrap_or_else(|e| e.into_inner().0);
            }
            want.clear();
            want.extend_from_slice(&w);
        }
        if want.is_empty() {
            if idle_since.elapsed() > IDLE_STOP {
                cur = None;
                spare = None;
            }
            continue;
        }
        idle_since = Instant::now();
        let frames = clip.frame_count().max(1);
        // au-delà de la fin réelle : la dernière image tient lieu des suivantes
        if let (Some(e), Some(f)) = (end, &last) {
            let mut cache = lock(&clip.cache);
            for &i in want.iter().filter(|&&i| i >= e) {
                cache.entry(i).or_insert_with(|| f.clone());
            }
            drop(cache);
            want.retain(|&i| i < e);
            if want.is_empty() {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
        }
        // avance possible sans relancer FFmpeg : une image demandée devant, à moins de 2 s
        let window = ((s.probe.fps * 2.0) as u32).min(frames / 2).max(1);
        let ahead = |p: &RgbaPipe| want.iter().any(|&i| i >= p.next && i - p.next < window);
        if !cur.as_ref().is_some_and(ahead) {
            if spare.as_ref().is_some_and(ahead) {
                cur = spare.take();
            } else {
                // saut : première image demandée qui n'est pas juste derrière la position
                let pos = cur.as_ref().map(|p| p.next);
                let target = want.iter().copied().find(|&i| pos.is_none_or(|n| !(i < n && n - i < window)));
                let Some(target) = target else {
                    std::thread::sleep(Duration::from_millis(2));
                    continue;
                };
                cur = None;
                match s.spawn(target) {
                    Ok(p) => cur = Some(p),
                    Err(e) => {
                        *lock(&s.error) = e;
                        failures += 1;
                        std::thread::sleep(Duration::from_millis(500 * failures.min(10) as u64));
                        continue;
                    }
                }
            }
        }
        let Some(p) = cur.as_mut() else { continue };
        let mut data = Vec::new();
        match p.read(&mut data) {
            Ok(true) => {
                failures = 0;
                let index = p.next - 1;
                if want.contains(&index) || last.is_none() {
                    let frame = Arc::new(Frame { index, format: TexFormat::Rgba8, data });
                    lock(&clip.cache).insert(index, frame.clone());
                    last = Some(frame);
                }
            }
            Ok(false) => {
                // fin du média : moins d'images qu'annoncé ? on retient la fin réelle
                let at = p.next;
                cur = None;
                if at < frames && at > 0 {
                    end = Some(end.map_or(at, |e| e.min(at)));
                } else if at == 0 {
                    failures += 1;
                    *lock(&s.error) = format!("{} : FFmpeg n'a rendu aucune image", clip.path.display());
                    std::thread::sleep(Duration::from_millis(200 * failures.min(10) as u64));
                }
            }
            Err(e) => {
                *lock(&s.error) = e;
                cur = None;
            }
        }
        // dernière seconde du média : le début est préparé pour la boucle
        if spare.is_none() && frames > window && cur.as_ref().is_some_and(|p| p.next + (s.probe.fps as u32).max(1) >= end.unwrap_or(frames)) {
            spare = s.spawn(0).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_live_media::ffmpeg;

    /// Attend que le cache du clip ait toutes ces images (en redemandant comme le lecteur).
    fn wait_for(clip: &Arc<Clip>, want: &[u32]) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            let missing: Vec<u32> = want.iter().copied().filter(|i| !lock(&clip.cache).contains_key(i)).collect();
            if missing.is_empty() {
                return true;
            }
            if let Some(s) = &clip.stream {
                s.request(clip, &missing);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// Avec un vrai FFmpeg (s'il y en a un) : une vidéo MPEG-4 et une image PNG sont lues
    /// directement, en avançant, après un saut et au retour au début.
    #[test]
    fn plays_a_video_that_is_not_hap() {
        let Some(exe) = ffmpeg::find() else {
            eprintln!("pas de FFmpeg : essai sauté");
            return;
        };
        let dir = std::env::temp_dir().join(format!("arklight-stream-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("mire.mp4");
        let png = dir.join("logo.png");
        let make = |args: &[&str], out: &std::path::Path| ffmpeg::command(&exe).args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"]).args(args).arg(out).status().map(|s| s.success()).unwrap_or(false);
        assert!(make(&["testsrc=size=320x180:rate=25", "-t", "4", "-c:v", "mpeg4"], &src));
        assert!(make(&["color=c=red:size=64x48", "-frames:v", "1"], &png));

        let clip = Arc::new(Clip::open(&src, 120.0, [160, 90]).unwrap());
        assert!(clip.stream.is_some() && !clip.still);
        assert_eq!((clip.track.width, clip.track.height, clip.frame_count()), (160, 90, 100));
        assert_eq!(clip.loop_beats, 8.0, "4 s à 120 BPM");
        assert!(clip.describe().contains("Lecture directe"), "{}", clip.describe());
        assert!(wait_for(&clip, &[0, 1, 2, 3]), "début");
        let f = clip.ready(2).unwrap();
        assert_eq!((f.format, f.data.len()), (TexFormat::Rgba8, 160 * 90 * 4));
        assert!(wait_for(&clip, &[70, 71]), "saut en avant");
        assert!(wait_for(&clip, &[98, 99, 0, 1]), "fin puis retour au début");
        assert!(lock(&clip.stream.as_ref().unwrap().error).is_empty());

        let still = Clip::open(&png, 120.0, [1920, 1080]).unwrap();
        assert!(still.still && still.stream.is_none());
        let f = still.ready(0).unwrap();
        assert_eq!((still.track.width, still.track.height), (64, 48));
        assert!(f.data[0] > 240 && f.data[1] < 10 && f.data[2] < 10 && f.data[3] == 255, "rouge : {:?}", &f.data[..4]);
        drop(clip);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
