//! Le presse-papiers du système (arboard).

use application::errors::ClipboardError;
use application::ports::Clipboard;

/// Le presse-papiers du système. Une seule instance pour la vie de l'app :
/// sous X11, c'est elle qui sert le texte copié tant qu'elle existe. Ouvert
/// au premier usage (rien au démarrage, et une machine sans affichage ne
/// l'empêche pas) ; un échec est réessayé à l'usage suivant.
#[derive(Default)]
pub struct SystemClipboard {
    inner: Option<arboard::Clipboard>,
}

impl SystemClipboard {
    pub fn new() -> Self {
        Self::default()
    }

    fn open(&mut self) -> Result<&mut arboard::Clipboard, ClipboardError> {
        if self.inner.is_none() {
            self.inner = Some(arboard::Clipboard::new().map_err(error)?);
        }
        self.inner
            .as_mut()
            .ok_or_else(|| ClipboardError("presse-papiers non ouvert".into()))
    }
}

impl std::fmt::Debug for SystemClipboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemClipboard")
            .field("open", &self.inner.is_some())
            .finish()
    }
}

fn error(e: arboard::Error) -> ClipboardError {
    ClipboardError(e.to_string())
}

/// Un presse-papiers vide, ou qui ne contient pas de texte, n'est pas une
/// erreur.
fn read_result(result: Result<String, arboard::Error>) -> Result<Option<String>, ClipboardError> {
    match result {
        Ok(text) if text.is_empty() => Ok(None),
        Ok(text) => Ok(Some(text)),
        Err(arboard::Error::ContentNotAvailable) => Ok(None),
        Err(e) => Err(error(e)),
    }
}

impl Clipboard for SystemClipboard {
    fn text(&mut self) -> Result<Option<String>, ClipboardError> {
        read_result(self.open()?.get_text())
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.open()?.set_text(text).map_err(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_presse_papiers_vide_ou_sans_texte_n_est_pas_une_erreur() {
        assert_eq!(
            read_result(Err(arboard::Error::ContentNotAvailable)),
            Ok(None)
        );
        assert_eq!(read_result(Ok(String::new())), Ok(None));
        assert_eq!(read_result(Ok("abc".into())), Ok(Some("abc".into())));
    }

    #[test]
    fn les_autres_erreurs_remontent() {
        let error = read_result(Err(arboard::Error::ClipboardOccupied)).expect_err("erreur");
        assert!(!error.0.is_empty());
    }
}
