//! Installation de FFmpeg par winget, quand ni celui d'ArkLight ni un autre n'est trouvé
//! (recherche, lecture et conversion : `arklight_live_media::ffmpeg`).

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
