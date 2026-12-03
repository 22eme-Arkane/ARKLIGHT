//! Mécaniques communes aux logiciels de 22eme ARKANE, extraites d'ARKLIGHT
//! (`arklight-desktop/src/update.rs`) pour ne pas les recopier d'un programme à l'autre.
//! ARKLIGHT pourra s'en servir à son tour (à décider avec Matthieu : ARKLIGHT n'est pas modifié ici).

pub mod crash;
pub mod news;
#[cfg(feature = "orakle")]
pub mod orakle;
pub mod single;
#[cfg(feature = "update")]
pub mod update;
