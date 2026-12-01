//! Moniteurs de l'interface (façon Resolume) : petites images de la timeline (canvas, avant
//! mapping), du média en aperçu et de la sortie après mapping, envoyées sur un port local à part
//! (port des commandes + 3, 47813 par défaut), seulement quand un moniteur est affiché.
//!
//! Chaque image : « ALMF », source (0 timeline, 1 média, 2 sortie après mapping), largeur, hauteur (u32, petit-boutien),
//! numéro (u64), puis largeur × hauteur × 4 octets RVBA. Le rendu ne fait que copier l'image dans
//! `Shared` (relue sans attendre la carte graphique) ; ce fil l'envoie, 25 fois par seconde au plus.

use crate::shared::{Shared, lock};
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Largeur des images des moniteurs (la hauteur suit les proportions du canvas).
pub const WIDTH: u32 = 512;

/// Une image d'un moniteur.
#[derive(Clone, Default)]
pub struct MonitorFrame {
    pub width: u32,
    pub height: u32,
    pub seq: u64,
    pub rgba: Arc<Vec<u8>>,
}

pub fn serve(listener: TcpListener, shared: Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.quitting() {
            return;
        }
        let Ok(stream) = stream else { continue };
        let s = shared.clone();
        let _ = std::thread::Builder::new().name("moniteur".into()).spawn(move || {
            s.monitor_watchers.fetch_add(1, Ordering::Relaxed);
            let _ = client(stream, &s);
            s.monitor_watchers.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

fn client(mut stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut sent = [0u64; 3];
    let mut header = Vec::with_capacity(24);
    while !shared.quitting() {
        std::thread::sleep(Duration::from_millis(40));
        for source in 0..3 {
            let frame = lock(&shared.monitor_frames)[source].clone();
            if frame.seq == sent[source] || frame.rgba.is_empty() {
                continue;
            }
            sent[source] = frame.seq;
            header.clear();
            header.extend_from_slice(b"ALMF");
            header.extend_from_slice(&(source as u32).to_le_bytes());
            header.extend_from_slice(&frame.width.to_le_bytes());
            header.extend_from_slice(&frame.height.to_le_bytes());
            header.extend_from_slice(&frame.seq.to_le_bytes());
            stream.write_all(&header)?;
            stream.write_all(&frame.rgba)?;
        }
    }
    Ok(())
}
