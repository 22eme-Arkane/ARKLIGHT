//! Sélection dans les chutiers (panneau Médias de la Timeline / du Live et page Médias), comme
//! dans FilmCraft : clic (celui-là seul), Ctrl+clic (ajouté / retiré), Maj+clic (plage), lasso
//! (glisser depuis un endroit vide). Les deux chutiers montrent les mêmes médias du show : ils
//! partagent la sélection. Glisser un média choisi emporte toute la sélection.

use crate::{AppWindow, show_view};
use std::cell::RefCell;

thread_local! {
    /// médias choisis (chemins) et ancre de Maj+clic
    static SEL: RefCell<(Vec<String>, Option<usize>)> = const { RefCell::new((Vec::new(), None)) };
}

/// Ce média est-il choisi ?
pub fn is_selected(path: &str) -> bool {
    SEL.with(|s| s.borrow().0.iter().any(|p| p == path))
}

/// Médias choisis.
pub fn selected() -> Vec<String> {
    SEL.with(|s| s.borrow().0.clone())
}

/// Clic sur le média n° `index` (−1 : clic dans le vide, la sélection est vidée).
pub fn click(app: &AppWindow, index: i32, ctrl: bool, shift: bool) {
    let Some(show) = show_view::current() else { return };
    let entries: Vec<(String, bool)> = show.media.iter().map(|m| (m.clone(), false)).collect();
    SEL.with(|s| {
        let mut s = s.borrow_mut();
        if index < 0 {
            *s = (Vec::new(), None);
        } else {
            let (sel, anchor) = crate::media_view::select_index(&entries, &s.0, s.1, index as usize, ctrl, shift);
            *s = (sel, anchor);
        }
    });
    // le média cliqué devient le média courant (aperçu, fiche de la page Médias)
    app.set_bin_selected(index);
    app.set_selected_media(index);
    show_view::refresh_bins(app, &show);
}

/// Rectangle de chaque média dans un chutier (x, y, largeur, hauteur), selon sa vue.
fn item_rect(view: &str, i: usize, width: f32) -> (f32, f32, f32, f32) {
    match view {
        "panel-grid" => {
            let cols = ((width / 128.0).floor() as usize).max(1);
            ((i % cols) as f32 * 128.0, (i / cols) as f32 * 104.0, 120.0, 96.0)
        }
        "page-grid" => {
            let cols = (((width - 16.0) / 196.0).floor() as usize).max(1);
            (12.0 + (i % cols) as f32 * 196.0, 12.0 + (i / cols) as f32 * 150.0, 184.0, 138.0)
        }
        "page-list" => (12.0, 12.0 + i as f32 * 42.0, width - 24.0, 40.0),
        // vue « Détails » : en-tête des colonnes (28 points) puis lignes de 26 points
        "page-details" => (12.0, 40.0 + i as f32 * 26.0, width - 24.0, 24.0),
        _ => (0.0, i as f32 * 50.0, width, 46.0),
    }
}

/// Médias touchés par un lasso (rectangle en points dans le chutier).
pub fn lassoed(view: &str, count: usize, rect: [f32; 4], width: f32) -> Vec<usize> {
    let [x0, y0, x1, y1] = rect;
    (0..count)
        .filter(|&i| {
            let (x, y, w, h) = item_rect(view, i, width);
            x < x1 && x + w > x0 && y < y1 && y + h > y0
        })
        .collect()
}

/// Fin d'un lasso : les médias touchés sont choisis (ajoutés avec Ctrl).
pub fn lasso(app: &AppWindow, view: &str, rect: [f32; 4], add: bool, width: f32) {
    let Some(show) = show_view::current() else { return };
    let hit: Vec<String> = lassoed(view, show.media.len(), rect, width).into_iter().filter_map(|i| show.media.get(i).cloned()).collect();
    SEL.with(|s| {
        let mut s = s.borrow_mut();
        if !add {
            s.0.clear();
        }
        for p in hit {
            if !s.0.contains(&p) {
                s.0.push(p);
            }
        }
        s.1 = None;
    });
    show_view::refresh_bins(app, &show);
}

/// Données glissées depuis un chutier : toute la sélection si ce média en fait partie (un chemin
/// par ligne), sinon ce média seul.
pub fn drag_text(path: &str) -> String {
    let sel = selected();
    if sel.len() > 1 && sel.iter().any(|p| p == path) { sel.join("\n") } else { path.to_string() }
}

#[cfg(test)]
mod tests {
    use super::lassoed;

    #[test]
    fn lasso_hits_the_media_it_crosses() {
        // liste : lignes de 46 points tous les 50
        assert_eq!(lassoed("panel-list", 5, [10.0, 60.0, 100.0, 140.0], 280.0), vec![1, 2]);
        // vignettes du panneau : 2 colonnes sur 264 points
        assert_eq!(lassoed("panel-grid", 6, [0.0, 0.0, 130.0, 110.0], 264.0), vec![0, 1, 2, 3]);
        assert_eq!(lassoed("panel-grid", 6, [0.0, 0.0, 100.0, 50.0], 264.0), vec![0]);
        // page Médias : cases de 184 × 138
        assert_eq!(lassoed("page-grid", 4, [200.0, 0.0, 250.0, 40.0], 800.0), vec![1]);
        assert!(lassoed("page-list", 3, [0.0, 500.0, 50.0, 600.0], 800.0).is_empty());
    }
}
