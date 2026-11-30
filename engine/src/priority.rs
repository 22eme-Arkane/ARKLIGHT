//! Priorités Windows : le show passe avant le reste de l'ordinateur.
//!
//! Le test d'endurance V0 a montré des trames DMX en retard (jusqu'à 128 ms) quand l'ordinateur
//! était très chargé : avec une priorité normale, Windows fait attendre le fil DMX. Le moteur
//! passe en priorité « supérieure à la normale », et le fil DMX en priorité « la plus haute »
//! (sans aller jusqu'au temps réel, qui peut bloquer la souris et le clavier).

/// Priorité d'un fil.
#[derive(Debug, Clone, Copy)]
pub enum Level {
    /// DMX : quelques microsecondes de calcul toutes les 23 ms, ne doit jamais attendre
    Highest,
    /// rendu vidéo, lecteur de clips
    AboveNormal,
}

/// Le moteur entier au-dessus des programmes ordinaires.
pub fn raise_process() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass};
        // SAFETY : appel Windows sur le processus courant, sans pointeur fourni par nous
        let ok = unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) };
        if ok == 0 {
            eprintln!("[priorité] impossible de relever la priorité du moteur");
        }
        // Minuteur de Windows à 1 ms (15,6 ms sinon, selon les autres programmes ouverts) : les
        // attentes courtes des fils (Link, OSC, réseau) durent ce qu'on leur demande. Sans ça,
        // la mesure Link entre deux logiciels échouait une fois sur deux ou trois.
        use windows_sys::Win32::Media::timeBeginPeriod;
        // SAFETY : simple réglage du processus, sans pointeur ; rendu par Windows à la fermeture
        if unsafe { timeBeginPeriod(1) } != 0 {
            eprintln!("[priorité] minuteur de 1 ms refusé par Windows");
        }
    }
}

/// Le fil appelant à ce niveau de priorité.
pub fn raise_thread(level: Level) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_HIGHEST};
        let p = match level {
            Level::Highest => THREAD_PRIORITY_HIGHEST,
            Level::AboveNormal => THREAD_PRIORITY_ABOVE_NORMAL,
        };
        // SAFETY : appel Windows sur le fil courant (pseudo-handle, rien à libérer)
        let ok = unsafe { SetThreadPriority(GetCurrentThread(), p) };
        if ok == 0 {
            eprintln!("[priorité] impossible de relever la priorité du fil ({level:?})");
        }
    }
    #[cfg(not(windows))]
    let _ = level;
}

/// Empêche la mise en veille de l'ordinateur et de l'écran (à rappeler toutes les quelques
/// secondes pendant la lecture). Le test d'endurance V0 a été suspendu près de 3 h par la veille
/// de Windows : en show, ça couperait la vidéo et la lumière.
pub fn keep_awake() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
        // SAFETY : simple signal à Windows (remet à zéro les minuteries de veille), sans pointeur
        unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) };
    }
}
