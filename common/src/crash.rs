//! Journal des plantages : toute panique (y compris dans un fil secondaire) est écrite, avec
//! l'heure, le fil, l'endroit du code et la pile d'appels, dans
//! `%APPDATA%\<dossier>\plantages.log`. Sans lui, un programme lancé sans console disparaît sans
//! laisser de trace ; avec lui, le prochain plantage dit exactement où il s'est produit.

use std::io::Write;
use std::path::PathBuf;

/// Fichier du journal pour ce dossier de réglages.
pub fn log_path(app_dir: &str) -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(app_dir).join("plantages.log"))
}

/// Installe le journal (à appeler au tout début de `main`). `program` : « interface », « moteur »…
/// Le comportement habituel d'une panique (message sur la console) est conservé.
pub fn install(app_dir: &str, program: &'static str) {
    let path = log_path(app_dir);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = &path {
            let _ = write_entry(path, program, info);
        }
        previous(info);
    }));
}

fn write_entry(path: &PathBuf, program: &str, info: &std::panic::PanicHookInfo<'_>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // journal borné : au-delà de 1 Mo, on repart d'un fichier neuf (l'ancien est gardé à côté)
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::rename(path, path.with_extension("log.ancien"));
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(sans message)".into());
    let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
    let thread = std::thread::current().name().unwrap_or("sans nom").to_string();
    writeln!(f, "=== {program} {} · horodatage unix {secs} · fil « {thread} »", env!("CARGO_PKG_VERSION"))?;
    writeln!(f, "{message}")?;
    writeln!(f, "à {place}")?;
    writeln!(f, "{}", std::backtrace::Backtrace::force_capture())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_written_to_the_log() {
        let dir = std::env::temp_dir().join(format!("arkane-plantage-{}", std::process::id()));
        let path = dir.join("plantages.log");
        let p2 = path.clone();
        std::panic::set_hook(Box::new(move |info| {
            let _ = write_entry(&p2, "essai", info);
        }));
        let r = std::thread::Builder::new().name("fil d'essai".into()).spawn(|| panic!("boum de test")).unwrap().join();
        let _ = std::panic::take_hook();
        assert!(r.is_err());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("boum de test") && text.contains("fil d'essai") && text.contains("crash.rs"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
