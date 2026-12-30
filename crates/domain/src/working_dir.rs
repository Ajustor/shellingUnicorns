//! Le dossier courant annoncé par le shell (OSC 7) :
//! `ESC ] 7 ; file://hôte/chemin BEL`. Ici seulement le décodage de
//! l'adresse `file://hôte/chemin` ; l'existence du dossier n'est pas
//! vérifiée (celui qui s'en sert le fera).

use std::path::PathBuf;

/// La forme des chemins du système où tourne le terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathStyle {
    /// `C:\Users\x` : l'adresse donne `/C:/Users/x`, ou `/c/Users/x`
    /// (MSYS, Git Bash), ou `/cygdrive/c/Users/x` (Cygwin).
    Windows,
    /// `/home/x`, tel quel.
    Unix,
}

impl PathStyle {
    /// Celle du système de compilation.
    pub const fn native() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Unix
        }
    }
}

/// Le dossier annoncé par `uri` (ce qui suit `ESC ] 7 ;`), si c'est une
/// adresse `file://` absolue de cette machine : hôte vide, `localhost` ou
/// `local_host` (le nom de cette machine, sans tenir compte de la casse ;
/// un nom complet et un nom court se valent). Un autre hôte (session SSH
/// distante) est ignoré. Les `%XX` sont décodés (UTF-8).
pub fn decode_osc7(uri: &[u8], local_host: &str, style: PathStyle) -> Option<PathBuf> {
    let uri = std::str::from_utf8(uri).ok()?;
    let scheme = uri.get(..7)?;
    if !scheme.eq_ignore_ascii_case("file://") {
        return None;
    }
    let rest = &uri[7..];
    let (host, path) = rest.split_at(rest.find('/')?);
    if !is_local(host, local_host) {
        return None;
    }
    let path = percent_decode(path)?;
    if path.contains('\0') {
        return None;
    }
    match style {
        PathStyle::Unix => Some(PathBuf::from(path)),
        PathStyle::Windows => windows_path(&path).map(PathBuf::from),
    }
}

fn is_local(host: &str, local_host: &str) -> bool {
    if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if local_host.is_empty() {
        return false;
    }
    let short = |name: &str| name.split('.').next().unwrap_or(name).to_owned();
    host.eq_ignore_ascii_case(local_host) || short(host).eq_ignore_ascii_case(&short(local_host))
}

/// `%XX` décodés ; un `%` mal formé ou un résultat qui n'est pas de
/// l'UTF-8 : rien.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            let hex = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `/C:/x`, `/c/x` ou `/cygdrive/c/x` → `C:\x` ; un autre chemin n'a pas
/// d'équivalent Windows sûr : rien.
fn windows_path(path: &str) -> Option<String> {
    let rest = path.strip_prefix('/')?;
    let rest = rest.strip_prefix("cygdrive/").unwrap_or(rest);
    let mut chars = rest.chars();
    let drive = chars.next().filter(char::is_ascii_alphabetic)?;
    let after = chars.as_str();
    let after = after.strip_prefix(':').unwrap_or(after);
    if !(after.is_empty() || after.starts_with(['/', '\\'])) {
        return None;
    }
    let tail = after.trim_start_matches(['/', '\\']).replace('/', "\\");
    Some(format!("{}:\\{tail}", drive.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const HOST: &str = "Licorne";

    #[rstest]
    #[case::hote_vide("file:///home/x", "/home/x")]
    #[case::localhost("file://localhost/home/x", "/home/x")]
    #[case::cette_machine("file://licorne/home/x", "/home/x")]
    #[case::nom_complet("file://licorne.lan/home/x", "/home/x")]
    #[case::schema_en_capitales("FILE://localhost/tmp", "/tmp")]
    #[case::racine("file://localhost/", "/")]
    #[case::espaces("file:///home/x/mon%20dossier", "/home/x/mon dossier")]
    #[case::utf8("file:///home/x/d%C3%A9p%C3%B4t", "/home/x/dépôt")]
    #[case::utf8_brut("file:///home/x/dépôt", "/home/x/dépôt")]
    #[case::pourcent_minuscules("file:///a%2fb", "/a/b")]
    fn unix(#[case] uri: &str, #[case] expected: &str) {
        assert_eq!(
            decode_osc7(uri.as_bytes(), HOST, PathStyle::Unix),
            Some(PathBuf::from(expected))
        );
    }

    #[rstest]
    #[case::hote_et_lecteur("file://licorne/C:/Users/x", r"C:\Users\x")]
    #[case::sans_hote("file:///C:/Users/x", r"C:\Users\x")]
    #[case::localhost("file://localhost/C:/Users/x", r"C:\Users\x")]
    #[case::msys("file:///c/Users/x", r"C:\Users\x")]
    #[case::cygwin("file:///cygdrive/d/projets", r"D:\projets")]
    #[case::lecteur_seul("file:///C:", r"C:\")]
    #[case::racine_du_lecteur("file:///C:/", r"C:\")]
    #[case::msys_lecteur_seul("file:///c", r"C:\")]
    #[case::msys_racine_du_lecteur("file:///d/", r"D:\")]
    #[case::lecteur_en_capitale("file:///e:/x", r"E:\x")]
    #[case::contre_obliques("file:///C:%5CUsers%5Cx", r"C:\Users\x")]
    #[case::espaces("file:///C:/Program%20Files", r"C:\Program Files")]
    #[case::utf8("file:///C:/Users/Ana%C3%AFs", r"C:\Users\Anaïs")]
    fn windows(#[case] uri: &str, #[case] expected: &str) {
        assert_eq!(
            decode_osc7(uri.as_bytes(), HOST, PathStyle::Windows),
            Some(PathBuf::from(expected))
        );
    }

    #[rstest]
    #[case::autre_hote("file://serveur/home/x")]
    #[case::autre_hote_complet("file://serveur.lan/home/x")]
    #[case::pas_file("http://localhost/home/x")]
    #[case::kitty("kitty-shell-cwd://localhost/home/x")]
    #[case::sans_barres("file:home/x")]
    #[case::sans_chemin("file://localhost")]
    #[case::vide("")]
    #[case::relatif("home/x")]
    #[case::pourcent_tronque("file:///home/x%2")]
    #[case::pourcent_invalide("file:///home/x%zz")]
    #[case::pas_utf8("file:///home/x%ff")]
    #[case::nul("file:///home/x%00y")]
    fn refuse_unix(#[case] uri: &str) {
        assert_eq!(decode_osc7(uri.as_bytes(), HOST, PathStyle::Unix), None);
    }

    #[rstest]
    #[case::chemin_unix("file:///home/x")]
    #[case::racine_unix("file:///")]
    #[case::lecteur_sans_barre("file:///C:Users")]
    #[case::deux_lettres("file:///cd/x")]
    #[case::pas_une_lettre("file:///1:/x")]
    #[case::autre_hote("file://serveur/C:/Users/x")]
    #[case::cygdrive_seul("file:///cygdrive")]
    fn refuse_windows(#[case] uri: &str) {
        assert_eq!(decode_osc7(uri.as_bytes(), HOST, PathStyle::Windows), None);
    }

    #[test]
    fn sans_nom_de_machine_seuls_vide_et_localhost_valent() {
        assert_eq!(
            decode_osc7(b"file://licorne/tmp", "", PathStyle::Unix),
            None
        );
        assert_eq!(
            decode_osc7(b"file://localhost/tmp", "", PathStyle::Unix),
            Some(PathBuf::from("/tmp"))
        );
    }

    #[test]
    fn des_octets_qui_ne_sont_pas_de_l_utf8_sont_refuses() {
        assert_eq!(decode_osc7(b"file:///\xff", HOST, PathStyle::Unix), None);
    }
}
