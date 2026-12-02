//! Une seule fenêtre du programme (mécanique d'ARKLIGHT, `arklight-desktop/src/single.rs`,
//! rendue réglable pour être partagée) : un second lancement passe son fichier à la fenêtre déjà
//! ouverte, puis s'arrête. Échange local (127.0.0.1), une ligne « <MOT>-OPEN<tab>chemin »,
//! réponse « <MOT>-OK ».

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

pub enum Claim {
    /// première fenêtre : elle écoute les lancements suivants
    Primary(TcpListener),
    /// une fenêtre du programme était déjà ouverte : elle a reçu le fichier
    Forwarded,
    /// port pris par un autre programme : fenêtre indépendante
    Alone,
}

/// Au lancement : devient la fenêtre du programme (`word` : « ARKLIGHT »…), ou passe `file` à
/// celle déjà ouverte sur ce `port`.
pub fn claim(port: u16, word: &str, file: Option<&Path>) -> Claim {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    match TcpListener::bind(addr) {
        Ok(l) => Claim::Primary(l),
        Err(_) => {
            let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else { return Claim::Alone };
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let path = file.map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).display().to_string()).unwrap_or_default();
            if s.write_all(format!("{word}-OPEN\t{path}\n").as_bytes()).is_err() {
                return Claim::Alone;
            }
            let mut reply = String::new();
            let _ = BufReader::new(&s).read_line(&mut reply);
            if reply.trim() == format!("{word}-OK") { Claim::Forwarded } else { Claim::Alone }
        }
    }
}

/// Fenêtre du programme : `on_open` reçoit le fichier de chaque lancement suivant (vide :
/// seulement montrer la fenêtre). Appelé depuis un fil à part.
pub fn listen(listener: TcpListener, word: &str, on_open: impl Fn(String) + Send + 'static) {
    let hello = format!("{word}-OPEN");
    let ok = format!("{word}-OK\n");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let Some(rest) = line.trim_end_matches(['\r', '\n']).strip_prefix(hello.as_str()) else { continue };
            let _ = (&stream).write_all(ok.as_bytes());
            on_open(rest.trim_start_matches('\t').to_owned());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_launch_passes_its_file() {
        // port libre pris au hasard (pas celui d'une fenêtre ouverte)
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let Claim::Primary(l) = claim(port, "ESSAI", None) else { panic!("première fenêtre attendue") };
        let (tx, rx) = std::sync::mpsc::channel();
        listen(l, "ESSAI", move |p| tx.send(p).unwrap());
        assert!(matches!(claim(port, "ESSAI", Some(Path::new(r"C:\shows\essai.json"))), Claim::Forwarded));
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), r"C:\shows\essai.json");
        assert!(matches!(claim(port, "ESSAI", None), Claim::Forwarded));
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), "");
        // un autre programme sur le même port ne répond pas pareil : fenêtre indépendante
        assert!(matches!(claim(port, "AUTRE", None), Claim::Alone));
    }
}
