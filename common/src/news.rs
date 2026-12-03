//! Nouveautés de chaque version (reprise de `arklight-desktop/src/news.rs` d'ARKLIGHT, comme
//! `core/release_notes.py` de PANDORA) : une section « ## X.Y.Z · AAAA-MM-JJ » par version dans
//! un fichier Markdown, la plus récente en tête. La fenêtre s'ouvre au lancement tant que « Ne
//! plus afficher jusqu'à la prochaine version » n'est pas cochée pour cette version. Lecture
//! seulement : l'interface de chaque logiciel dessine la fenêtre.

/// Les versions : (numéro, date AAAA-MM-JJ, corps en Markdown).
pub fn parse(text: &str) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("## ")
            && let Some((v, d)) = head.split_once(" · ")
            && v.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            out.push((v.trim().to_owned(), d.trim().to_owned(), String::new()));
        } else if let Some(last) = out.last_mut() {
            last.2.push_str(line);
            last.2.push('\n');
        }
    }
    out
}

/// Paragraphes et puces d'un corps Markdown simple (gras retiré) : (« p », « li » ou « lead »,
/// texte) ; « lead » : un paragraphe tout en gras (le chapeau de la version).
pub fn lines(body: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut cur: Option<(String, String)> = None;
    let flush = |cur: &mut Option<(String, String)>, out: &mut Vec<(String, String)>| {
        if let Some((kind, text)) = cur.take() {
            let t = text.trim();
            let lead = kind == "p" && t.starts_with("**") && t.ends_with("**") && t.matches("**").count() == 2;
            out.push((if lead { "lead".into() } else { kind }, t.replace("**", "")));
        }
    };
    for line in body.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() || l.trim_start().starts_with("<!--") {
            flush(&mut cur, &mut out);
        } else if let Some(item) = l.strip_prefix("- ") {
            flush(&mut cur, &mut out);
            cur = Some(("li".into(), item.to_owned()));
        } else if let Some((_, t)) = cur.as_mut() {
            t.push(' ');
            t.push_str(l.trim());
        } else {
            cur = Some(("p".into(), l.trim().to_owned()));
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// Date lisible (« 3 décembre 2026 », « December 3, 2026 »).
pub fn date_text(iso: &str, english: bool) -> String {
    const FR_M: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
    const EN_M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let p: Vec<u32> = iso.split('-').filter_map(|x| x.parse().ok()).collect();
    let [y, m, d] = p[..] else { return iso.to_owned() };
    let Some(i) = (m as usize).checked_sub(1).filter(|i| *i < 12) else { return iso.to_owned() };
    if english { format!("{} {d}, {y}", EN_M[i]) } else { format!("{} {} {y}", if d == 1 { "1er".to_owned() } else { d.to_string() }, FR_M[i]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_lines() {
        let text = "# Nouveautés\n\n<!-- note -->\n\n## 0.7.0 · 2026-12-03\n\n**Le chapeau.**\n\n- **Un.** premier\n  suite\n- Deux\n\n## 0.6.0 · 2026-11-30\n\nTexte.\n";
        let v = parse(text);
        assert_eq!(v.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), vec!["0.7.0", "0.6.0"]);
        let l = lines(&v[0].2);
        assert_eq!(l, vec![("lead".into(), "Le chapeau.".into()), ("li".into(), "Un. premier suite".into()), ("li".into(), "Deux".into())]);
        assert_eq!(date_text("2026-12-03", false), "3 décembre 2026");
        assert_eq!(date_text("2026-12-01", false), "1er décembre 2026");
        assert_eq!(date_text("2026-12-03", true), "December 3, 2026");
    }
}
