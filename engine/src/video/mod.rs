//! Vidéo : lecture des clips calés sur le tempo, sortie plein écran (wgpu).
//!
//! Deux fils : le **lecteur** lit et décompresse à l'avance les images qui vont être affichées
//! (selon l'horloge maître), le **rendu** (fil principal) ne fait qu'envoyer à la carte
//! graphique l'image prête. Image pas prête à temps : la dernière reste à l'écran.
//!
//! Les clips HAP sont lus par le lecteur lui-même ; les autres formats (H.264, ProRes, images…)
//! sont décodés par FFmpeg, chacun dans son fil (`stream`).

pub mod colors;
pub mod hap;
pub mod mapping;
pub use arklight_live_media::mov;
pub mod output;
pub mod stream;
pub mod testclip;
pub mod title;

use crate::shared::{Shared, lock};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Images préparées à l'avance (environ 0,2 s à 60 i/s).
const LOOKAHEAD: usize = 12;
/// Pas de la prévision : une image de sortie à 60 i/s.
const LOOKAHEAD_STEP: f64 = 1.0 / 60.0;
/// Images gardées derrière l'instant présent (2 pas, environ 33 ms).
const KEEP_BEHIND: i64 = 2;

/// Image décompressée, prête pour la carte graphique.
pub struct Frame {
    pub index: u32,
    pub format: hap::TexFormat,
    pub data: Vec<u8>,
}

pub struct Clip {
    /// fichier lu (le média optimisé quand il remplace le média du show)
    pub path: PathBuf,
    /// média demandé par le show
    pub source: PathBuf,
    pub media_bpm: f64,
    pub track: mov::Track,
    pub format: hap::TexFormat,
    /// longueur de la boucle, en temps : le clip se cale sur le tempo
    pub loop_beats: f64,
    cache: Mutex<HashMap<u32, Arc<Frame>>>,
    /// image fixe préparée au chargement (titre, image) : jamais relue ni retirée du cache
    pub still: bool,
    /// média pas en HAP, décodé par FFmpeg dans son propre fil
    pub stream: Option<stream::Stream>,
}

pub use arklight_live_media::optimized_path;

/// Taille de canvas quand on n'en connaît pas (aperçu d'un média).
pub const DEFAULT_CANVAS: [u32; 2] = [1920, 1080];

impl Clip {
    /// Ouvre un clip. `clip_bpm` : tempo auquel le clip a été conçu (sa durée y fait un nombre
    /// entier de temps). Un média pas en HAP (H.264…) est remplacé par son média optimisé s'il
    /// existe (« nom_HAP.mov » à côté) : « Utiliser le média optimisé si disponible », comme dans
    /// Resolve ; sinon il est lu directement par FFmpeg, ramené à la taille du `canvas`.
    pub fn open(path: &Path, clip_bpm: f64, canvas: [u32; 2]) -> Result<Clip, String> {
        let hap_error = match Self::open_hap(path, clip_bpm) {
            Ok(clip) => return Ok(clip),
            Err(e) => e,
        };
        if let Some(p) = optimized_path(path).filter(|p| p.is_file()) {
            match Self::open_hap(&p, clip_bpm) {
                Ok(mut clip) => {
                    clip.source = path.to_path_buf();
                    return Ok(clip);
                }
                Err(e) => eprintln!("[vidéo] média optimisé {} illisible ({e}) : lecture directe", p.display()),
            }
        }
        // déjà un fichier HAP, mais abîmé : FFmpeg n'y ferait pas mieux
        if mov::open(path).is_ok_and(|t| hap::codec_format(&t.codec).is_some()) {
            return Err(hap_error);
        }
        Self::open_stream(path, clip_bpm, canvas)
    }

    /// Média lu par FFmpeg (tous les formats qu'il connaît) ; une image est décodée tout de suite.
    fn open_stream(path: &Path, clip_bpm: f64, canvas: [u32; 2]) -> Result<Clip, String> {
        let exe = arklight_live_media::ffmpeg::find().ok_or("pas en HAP, et FFmpeg introuvable pour le lire directement")?;
        let probe = arklight_live_media::ffmpeg::probe(&exe, path)?;
        let (w, h) = arklight_live_media::ffmpeg::fit(probe.width, probe.height, canvas);
        let frames = probe.frames();
        let track = mov::Track { codec: *b"ffmp", width: w, height: h, fps: probe.fps, samples: vec![(0, 0); frames as usize] };
        let loop_beats = (track.duration() * clip_bpm / 60.0).round().max(1.0);
        let base = Clip {
            path: path.to_path_buf(),
            source: path.to_path_buf(),
            media_bpm: clip_bpm,
            track,
            format: hap::TexFormat::Rgba8,
            loop_beats,
            cache: Mutex::new(HashMap::new()),
            still: false,
            stream: None,
        };
        if probe.still {
            let mut pipe = arklight_live_media::ffmpeg::RgbaPipe::spawn(&exe, path, &probe, 0, w, h, false)?;
            let mut data = Vec::new();
            if !pipe.read(&mut data)? {
                return Err("image illisible".into());
            }
            lock(&base.cache).insert(0, Arc::new(Frame { index: 0, format: hap::TexFormat::Rgba8, data }));
            return Ok(Clip { still: true, ..base });
        }
        Ok(Clip { stream: Some(stream::Stream::new(exe, path.to_path_buf(), probe, w, h)), ..base })
    }

    /// Lu par FFmpeg alors que son média optimisé existe maintenant (à rouvrir en HAP).
    pub fn optimized_now(&self) -> bool {
        self.track.codec == *b"ffmp" && optimized_path(&self.source).is_some_and(|p| p.is_file())
    }

    fn open_hap(path: &Path, clip_bpm: f64) -> Result<Clip, String> {
        let track = mov::open(path)?;
        let format = hap::codec_format(&track.codec)
            .ok_or_else(|| format!("format « {} » : seuls les clips HAP sont lus (Hap, Hap Alpha, Hap Q, Hap R)", track.codec_name()))?;
        if track.width == 0 || track.height == 0 || track.width > 16384 || track.height > 16384 {
            return Err(format!("taille d'image impossible ({}×{})", track.width, track.height));
        }
        let loop_beats = (track.duration() * clip_bpm / 60.0).round().max(1.0);
        Ok(Clip { path: path.to_path_buf(), source: path.to_path_buf(), media_bpm: clip_bpm, track, format, loop_beats, cache: Mutex::new(HashMap::new()), still: false, stream: None })
    }

    /// Clip de titrage : le texte dessiné une fois, à la taille du canvas (multiple de 4).
    pub fn title(key: &Path, title: &arklight_live_protocol::show::Title, canvas: [u32; 2]) -> Result<Clip, String> {
        let (w, h) = ((canvas[0].clamp(16, 8192) / 4) * 4, (canvas[1].clamp(16, 8192) / 4) * 4);
        let data = title::render(title, w, h)?;
        let track = mov::Track { codec: *b"Text", width: w, height: h, fps: 1.0, samples: vec![(0, 0)] };
        let frame = Arc::new(Frame { index: 0, format: hap::TexFormat::Rgba8, data });
        let cache = Mutex::new(HashMap::from([(0, frame)]));
        Ok(Clip { path: key.to_path_buf(), source: key.to_path_buf(), media_bpm: 120.0, track, format: hap::TexFormat::Rgba8, loop_beats: 1.0, cache, still: true, stream: None })
    }

    pub fn frame_count(&self) -> u32 {
        self.track.samples.len() as u32
    }

    /// Image à afficher pour une position de l'horloge.
    pub fn frame_at(&self, beats: f64) -> u32 {
        let n = self.frame_count().max(1);
        let beats = if beats.is_finite() { beats } else { 0.0 };
        let p = beats.rem_euclid(self.loop_beats) / self.loop_beats;
        ((p * n as f64).floor() as u32).min(n - 1)
    }

    /// Image prête, si le lecteur l'a déjà préparée.
    pub fn ready(&self, index: u32) -> Option<Arc<Frame>> {
        lock(&self.cache).get(&index).cloned()
    }

    pub fn describe(&self) -> String {
        let format = match &self.stream {
            Some(s) => format!("Lecture directe ({})", s.probe.codec),
            None if self.track.codec == *b"ffmp" => "Image".to_string(),
            None => self.format.name().to_string(),
        };
        format!(
            "{} {}×{} · {:.2} i/s · {} images · boucle de {} temps",
            format,
            self.track.width,
            self.track.height,
            self.track.fps,
            self.frame_count(),
            self.loop_beats
        )
    }
}

/// Fil du lecteur : prépare les prochaines images du show selon l'horloge (tous les clips qui
/// seront visibles dans les ~0,2 s à venir, y compris le début du clip suivant).
pub fn reader(shared: &Shared) {
    crate::priority::raise_thread(crate::priority::Level::AboveNormal);
    let mut files: HashMap<PathBuf, File> = HashMap::new();
    let mut raw: Vec<u8> = Vec::new();
    let mut decoder = snap::raw::Decoder::new();
    let mut wanted: Vec<(usize, u32)> = Vec::with_capacity(LOOKAHEAD * crate::show::MAX_LAYERS);
    let mut layers = Vec::with_capacity(crate::show::MAX_LAYERS);
    let mut firsts = Vec::new();
    let mut edges = Vec::new();
    let mut samples: Vec<f64> = Vec::with_capacity(LOOKAHEAD + KEEP_BEHIND as usize + 16);
    let mut stream_missing: Vec<u32> = Vec::with_capacity(LOOKAHEAD * 4);
    // toutes les pistes sur la timeline : un retour à la timeline immédiat trouve son image prête
    let timeline_only = crate::live::LiveSnapshot::default();
    let mut last_turn = std::time::Instant::now();
    let mut slow_logged = 0u32;
    while !shared.quitting() {
        // diagnostic : un tour du lecteur anormalement long (fil bloqué, lecture lente)
        let turn = last_turn.elapsed();
        last_turn = std::time::Instant::now();
        if turn > Duration::from_millis(20) && slow_logged < 30 {
            slow_logged += 1;
            println!("[lecteur] tour de {:.1} ms au temps {:.3}", turn.as_secs_f64() * 1000.0, shared.transport().beats);
        }
        let (show, live) = shared.show_and_live();
        // images des prochains instants : (clip, image)
        let t = shared.transport();
        wanted.clear();
        // instants à préparer, du plus urgent au plus lointain : par pas de 1/60 s à partir d'un
        // peu avant maintenant (la sortie peut avoir lu l'horloge quelques ms plus tôt que ce fil),
        // plus juste avant et juste après chaque changement de contenu (bascule de case, bord de
        // clip) : la dernière image avant une bascule peut ne durer qu'une fraction de
        // milliseconde et passer entre deux pas (essai V2 : 8 images manquantes, toutes là)
        samples.clear();
        if t.playing {
            let step = LOOKAHEAD_STEP * t.bpm / 60.0;
            samples.extend((-KEEP_BEHIND..LOOKAHEAD as i64).map(|k| t.beats + k as f64 * step));
            show.video_edges(t.beats - KEEP_BEHIND as f64 * step, t.beats + LOOKAHEAD as f64 * step, &live, &mut edges);
            for &e in &edges {
                samples.push(e - 1e-6);
                samples.push(e + 1e-6);
            }
            samples.sort_by(f64::total_cmp);
        } else {
            samples.push(t.beats);
        }
        for &beat in &samples {
            show.layers_at(beat.max(0.0), &live, &mut layers);
            for l in &layers {
                let key = (Arc::as_ptr(&l.clip) as usize, l.clip.frame_at(l.local));
                if !wanted.contains(&key) {
                    wanted.push(key);
                }
            }
        }
        // lancements possibles à tout instant : premières images des cases, timeline sous les cases
        show.slot_first_frames(&mut firsts);
        for (clip, local) in &firsts {
            let key = (Arc::as_ptr(clip) as usize, clip.frame_at(*local));
            if !wanted.contains(&key) {
                wanted.push(key);
            }
        }
        for k in 0..3 {
            let ahead = if t.playing { k as f64 * LOOKAHEAD_STEP * t.bpm / 60.0 } else { 0.0 };
            show.layers_at(t.beats + ahead, &crate::live::LiveSnapshot { rev: show.rev, masters: live.masters, ..timeline_only }, &mut layers);
            for l in &layers {
                let key = (Arc::as_ptr(&l.clip) as usize, l.clip.frame_at(l.local));
                if !wanted.contains(&key) {
                    wanted.push(key);
                }
            }
        }
        // aperçu live (scène, case ou pattern dans le moniteur) : ses prochaines images aussi
        if shared.monitor_watchers.load(std::sync::atomic::Ordering::Relaxed) > 0
            && let Some((pbeats, psnap)) = shared.preview_live_now(&show, &live)
        {
            for k in -1..4i64 {
                show.layers_at((pbeats + k as f64 * LOOKAHEAD_STEP * t.bpm / 60.0).max(0.0), &psnap, &mut layers);
                for l in &layers {
                    let key = (Arc::as_ptr(&l.clip) as usize, l.clip.frame_at(l.local));
                    if !wanted.contains(&key) {
                        wanted.push(key);
                    }
                }
            }
        }
        // média en aperçu (moniteur de l'interface) : ses images suivent l'horloge
        let preview = if shared.monitor_watchers.load(std::sync::atomic::Ordering::Relaxed) > 0 { lock(&shared.preview).clone() } else { None };
        if let Some(p) = &preview {
            let clock = *lock(&shared.preview_clock);
            for k in 0..4 {
                // lecture propre : images d'après sa propre horloge, à la vitesse du média
                let (at, ahead) = match clock.own {
                    Some(playing) => (clock.beats(0.0, p.media_bpm), if playing { k as f64 * LOOKAHEAD_STEP * p.media_bpm / 60.0 } else { 0.0 }),
                    None => (t.beats, if t.playing { k as f64 * LOOKAHEAD_STEP * t.bpm / 60.0 } else { 0.0 }),
                };
                let key = (Arc::as_ptr(p) as usize, p.frame_at(at + ahead));
                if !wanted.contains(&key) {
                    wanted.push(key);
                }
            }
            let id = Arc::as_ptr(p) as usize;
            lock(&p.cache).retain(|i, _| wanted.contains(&(id, *i)));
        }
        for clip in show.clips.iter().filter(|c| !c.still) {
            let id = Arc::as_ptr(clip) as usize;
            lock(&clip.cache).retain(|i, _| wanted.contains(&(id, *i)));
        }
        files.retain(|path, _| show.clips.iter().any(|c| &c.path == path) || preview.as_ref().is_some_and(|p| &p.path == path));

        // médias lus par FFmpeg : chacun a son fil, on lui dit seulement quelles images manquent
        for clip in show.clips.iter().chain(preview.iter()) {
            let Some(s) = &clip.stream else { continue };
            let id = Arc::as_ptr(clip) as usize;
            stream_missing.clear();
            {
                let cache = lock(&clip.cache);
                stream_missing.extend(wanted.iter().filter(|(c, i)| *c == id && !cache.contains_key(i)).map(|&(_, i)| i));
            }
            s.request(clip, &stream_missing);
            if let Some(e) = s.take_error() {
                lock(&shared.video).last_error = e;
            }
        }

        let missing = wanted.iter().find_map(|&(id, i)| {
            let clip = show.clips.iter().chain(preview.iter()).find(|c| Arc::as_ptr(c) as usize == id && !c.still && c.stream.is_none())?;
            (!lock(&clip.cache).contains_key(&i)).then(|| (clip.clone(), i))
        });
        let Some((clip, index)) = missing else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        if !files.contains_key(&clip.path) {
            match File::open(&clip.path) {
                Ok(f) => {
                    files.insert(clip.path.clone(), f);
                }
                Err(e) => {
                    lock(&shared.video).last_error = format!("clip illisible : {e}");
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
        }
        let Some((offset, size)) = clip.track.samples.get(index as usize).copied() else { continue };
        raw.resize(size as usize, 0);
        let read = files.get_mut(&clip.path).map(|f| f.seek(SeekFrom::Start(offset)).and_then(|_| f.read_exact(&mut raw)));
        if let Some(Err(e)) = read {
            lock(&shared.video).last_error = format!("lecture de l'image {index} : {e}");
            files.remove(&clip.path); // rouvert au prochain tour (clé USB rebranchée…)
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        let mut data = Vec::with_capacity(clip.format.data_len(clip.track.width, clip.track.height));
        let expected = clip.format.data_len(clip.track.width, clip.track.height);
        match hap::decode(&raw, &mut data, &mut decoder) {
            Ok(format) if data.len() >= expected => {
                data.truncate(expected);
                lock(&clip.cache).insert(index, Arc::new(Frame { index, format, data }));
            }
            Ok(_) => {
                lock(&shared.video).last_error = format!("image {index} trop courte");
                insert_placeholder(&clip, index);
            }
            Err(e) => {
                lock(&shared.video).last_error = format!("image {index} : {e}");
                insert_placeholder(&clip, index);
            }
        }
    }
}

/// Image abîmée : on la marque comme « prête » en reprenant la plus proche déjà décodée, pour
/// ne pas la relire en boucle ; à défaut, le rendu garde simplement la dernière image.
fn insert_placeholder(clip: &Clip, index: u32) {
    let mut cache = lock(&clip.cache);
    let near = cache.values().min_by_key(|f| f.index.abs_diff(index)).cloned();
    if let Some(f) = near {
        cache.insert(index, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un .mp4 (pas en HAP) dont le média optimisé existe : c'est lui qui est lu.
    #[test]
    fn uses_the_optimized_media_when_present() {
        let dir = std::env::temp_dir().join(format!("arklight-optimise-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("rush.mp4");
        std::fs::write(&src, b"pas une video HAP").unwrap();
        assert!(Clip::open(&src, 120.0, DEFAULT_CANVAS).is_err(), "sans média optimisé : illisible");
        let hap = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("media").join("test.mov");
        std::fs::copy(&hap, dir.join("rush_HAP.mov")).unwrap();
        let clip = Clip::open(&src, 120.0, DEFAULT_CANVAS).expect("le média optimisé est lu");
        assert!(clip.path.ends_with("rush_HAP.mov") && clip.source == src);
        assert_eq!(optimized_path(&dir.join("rush_HAP.mov")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn frame_follows_beats() {
        let dir = std::env::temp_dir().join(format!("arklight-live-clip-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("c.mov");
        testclip::TestClip { width: 32, height: 16, fps: 30, bpm: 120.0, beats: 8 }.write(&path).unwrap();
        let clip = Clip::open(&path, 120.0, DEFAULT_CANVAS).unwrap();
        assert_eq!(clip.loop_beats, 8.0);
        assert_eq!(clip.frame_count(), 120);
        assert_eq!(clip.frame_at(0.0), 0);
        assert_eq!(clip.frame_at(4.0), 60);
        assert_eq!(clip.frame_at(8.0), 0, "boucle");
        assert_eq!(clip.frame_at(-1.0), 105);
        assert_eq!(clip.frame_at(f64::INFINITY), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
