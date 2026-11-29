//! FFmpeg, pour « Générer un média optimisé » (HAP Q). Il n'est pas fourni avec ARKLIGHT LIVE :
//! on le cherche là où il s'installe d'habitude (PATH, winget, C:\ffmpeg), y compris après une
//! installation faite pendant que l'interface tourne (son PATH à elle n'est alors pas à jour).

use std::path::{Path, PathBuf};

const EXE: &str = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };

/// Dossiers où FFmpeg se trouve d'habitude, dans l'ordre où on les essaie.
fn candidates(path_var: Option<std::ffi::OsString>, local_app_data: Option<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("ARKLIGHT_FFMPEG") {
        out.push(PathBuf::from(p));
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
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        out.push(PathBuf::from(pf).join("ffmpeg").join("bin").join(EXE));
    }
    out
}

/// Premier FFmpeg trouvé sur le disque.
fn find_in(path_var: Option<std::ffi::OsString>, local_app_data: Option<PathBuf>) -> Option<PathBuf> {
    candidates(path_var, local_app_data).into_iter().find(|p| p.is_file())
}

/// FFmpeg de cet ordinateur, s'il y en a un.
pub fn find() -> Option<PathBuf> {
    find_in(std::env::var_os("PATH"), std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
}

fn command(exe: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// FFmpeg trouvé et capable d'écrire du HAP (encodeur « hap » présent dans sa version).
pub fn find_with_hap() -> Result<PathBuf, String> {
    let exe = find().ok_or_else(|| "FFmpeg n'est pas installé".to_string())?;
    let out = command(&exe).args(["-hide_banner", "-encoders"]).output().map_err(|e| format!("FFmpeg : {e}"))?;
    let list = String::from_utf8_lossy(&out.stdout);
    if list.lines().any(|l| l.split_whitespace().nth(1) == Some("hap")) {
        Ok(exe)
    } else {
        Err("cette version de FFmpeg n'a pas l'encodeur HAP (prendre une version « full »)".into())
    }
}

/// Ouvre une console qui installe FFmpeg avec winget (l'utilisateur y voit et accepte la licence) ;
/// `done` est appelé quand la console se ferme.
pub fn install_with_winget(done: impl FnOnce() + Send + 'static) -> Result<(), String> {
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/C", "winget install --id Gyan.FFmpeg -e --source winget & echo. & pause"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
    }
    let mut child = cmd.spawn().map_err(|e| format!("winget : {e}"))?;
    std::thread::Builder::new()
        .name("installation de FFmpeg".into())
        .spawn(move || {
            let _ = child.wait();
            done();
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Convertit `src` en HAP Q (`out`) : pour les vidéos qui ne sont pas déjà en HAP.
pub fn optimize(exe: &Path, src: &Path, out: &Path) -> Result<(), String> {
    let o = command(exe)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(src)
        .args(["-an", "-c:v", "hap", "-format", "hap_q", "-chunks", "4"])
        .arg(out)
        .output()
        .map_err(|e| format!("FFmpeg : {e}"))?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("FFmpeg a échoué").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_ffmpeg_installed_by_winget_after_launch() {
        // PATH sans FFmpeg (celui hérité au lancement), mais un paquet winget installé depuis
        let dir = std::env::temp_dir().join(format!("arklight-ffmpeg-{}", std::process::id()));
        let bin = dir.join("Microsoft").join("WinGet").join("Packages").join("Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe").join("ffmpeg-7.1-full_build").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(EXE), b"").unwrap();
        let empty_path = Some(std::ffi::OsString::from(dir.join("rien").as_os_str()));
        assert_eq!(find_in(empty_path.clone(), Some(dir.clone())), Some(bin.join(EXE)));
        assert_eq!(find_in(empty_path, Some(dir.join("ailleurs"))).filter(|p| p.starts_with(&dir)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
