//! L'état de la saisie par l'IME : le texte en composition (dessiné au
//! curseur) et ce qui part au shell.
//!
//! Sous Windows (winit 0.30), une composition arrive entre `Enabled` et
//! `Disabled` : des `Preedit(texte)`, puis `Preedit("")` et `Commit`. Les
//! touches tapées pendant la composition arrivent aussi en `KeyboardInput`
//! (`Process` sous Windows, du texte ailleurs) : elles sont à l'IME, pas
//! au shell. « En composition » veut dire : un texte de composition non
//! vide ; il se vide au `Commit`, au `Disabled` et à la perte du focus,
//! pour que le clavier ne reste jamais avalé.

use winit::event::Ime;

use crate::instances::Preedit;

/// Ce que la fenêtre doit faire après un événement de l'IME.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeOutcome {
    /// Rien de visible n'a changé.
    Nothing,
    /// Le texte en composition a changé : redessiner.
    Redraw,
    /// Du texte validé, à envoyer au shell (le dessin change aussi).
    Commit(String),
}

/// La composition en cours.
#[derive(Debug, Default)]
pub struct ImeState {
    preedit: String,
    /// Le curseur de l'IME dans la composition (octets), s'il est donné.
    caret: Option<usize>,
}

impl ImeState {
    pub fn on_event(&mut self, event: &Ime) -> ImeOutcome {
        match event {
            Ime::Enabled => ImeOutcome::Nothing,
            Ime::Preedit(text, range) => {
                let caret = range.map(|(_, end)| end);
                if *text == self.preedit && caret == self.caret {
                    ImeOutcome::Nothing
                } else {
                    self.preedit.clone_from(text);
                    self.caret = caret;
                    ImeOutcome::Redraw
                }
            }
            Ime::Commit(text) => {
                self.preedit.clear();
                if text.is_empty() {
                    ImeOutcome::Nothing
                } else {
                    ImeOutcome::Commit(text.clone())
                }
            }
            Ime::Disabled => {
                if self.clear() {
                    ImeOutcome::Redraw
                } else {
                    ImeOutcome::Nothing
                }
            }
        }
    }

    /// Vide la composition ; rend `true` s'il y en avait une.
    fn clear(&mut self) -> bool {
        let had = !self.preedit.is_empty();
        self.preedit.clear();
        had
    }

    /// Le texte en composition, s'il y en a un.
    pub fn preedit(&self) -> Option<&str> {
        (!self.preedit.is_empty()).then_some(self.preedit.as_str())
    }

    /// La composition à dessiner, avec le curseur de l'IME.
    pub fn view(&self) -> Option<Preedit<'_>> {
        self.preedit().map(|text| Preedit {
            text,
            caret: self.caret,
        })
    }

    /// Une touche (`KeyboardInput`) va-t-elle au shell ? Pas pendant une
    /// composition : elle est à l'IME.
    pub fn passes_keys(&self) -> bool {
        self.preedit.is_empty()
    }

    /// Faut-il ramener la vue en bas (comme une frappe) ? Pendant une
    /// composition, si l'historique est remonté (`scroll_offset` lignes) :
    /// la composition et la fenêtre de l'IME vont au curseur vivant.
    pub fn reveals_cursor(&self, scroll_offset: u32) -> bool {
        scroll_offset > 0 && self.preedit().is_some()
    }

    /// La fenêtre perd le focus : la composition est abandonnée. Rend
    /// `true` s'il y en avait une (à redessiner).
    pub fn focus_lost(&mut self) -> bool {
        self.clear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preedit(text: &str) -> Ime {
        Ime::Preedit(text.into(), Some((text.len(), text.len())))
    }

    #[test]
    fn la_composition_est_gardee_et_avale_les_touches() {
        let mut ime = ImeState::default();
        assert_eq!(ime.on_event(&Ime::Enabled), ImeOutcome::Nothing);
        assert!(ime.passes_keys(), "IME active sans composition");
        assert_eq!(ime.on_event(&preedit("にほ")), ImeOutcome::Redraw);
        assert_eq!(ime.preedit(), Some("にほ"));
        assert!(!ime.passes_keys());
        // Le même texte : rien à redessiner.
        assert_eq!(ime.on_event(&preedit("にほ")), ImeOutcome::Nothing);
    }

    /// La séquence de Windows : `Preedit("")` puis `Commit`.
    #[test]
    fn la_validation_part_au_shell_et_rend_le_clavier() {
        let mut ime = ImeState::default();
        ime.on_event(&Ime::Enabled);
        ime.on_event(&preedit("にほんご"));
        assert_eq!(
            ime.on_event(&Ime::Preedit(String::new(), None)),
            ImeOutcome::Redraw
        );
        assert_eq!(ime.preedit(), None);
        assert!(ime.passes_keys());
        assert_eq!(
            ime.on_event(&Ime::Commit("日本語".into())),
            ImeOutcome::Commit("日本語".into())
        );
        assert_eq!(ime.on_event(&Ime::Disabled), ImeOutcome::Nothing);
    }

    /// Un `Commit` sans `Preedit("")` avant (autres systèmes) vide aussi.
    #[test]
    fn une_validation_directe_vide_la_composition() {
        let mut ime = ImeState::default();
        ime.on_event(&preedit("か"));
        assert_eq!(
            ime.on_event(&Ime::Commit("家".into())),
            ImeOutcome::Commit("家".into())
        );
        assert_eq!(ime.preedit(), None);
        assert!(ime.passes_keys());
    }

    #[test]
    fn une_validation_vide_n_envoie_rien() {
        let mut ime = ImeState::default();
        assert_eq!(
            ime.on_event(&Ime::Commit(String::new())),
            ImeOutcome::Nothing
        );
    }

    #[test]
    fn desactiver_l_ime_abandonne_la_composition() {
        let mut ime = ImeState::default();
        ime.on_event(&preedit("にほ"));
        assert_eq!(ime.on_event(&Ime::Disabled), ImeOutcome::Redraw);
        assert_eq!(ime.preedit(), None);
        assert!(ime.passes_keys());
    }

    #[test]
    fn perdre_le_focus_abandonne_la_composition() {
        let mut ime = ImeState::default();
        assert!(!ime.focus_lost());
        ime.on_event(&preedit("にほ"));
        assert!(ime.focus_lost());
        assert_eq!(ime.preedit(), None);
        assert!(ime.passes_keys());
    }

    #[test]
    fn le_curseur_de_l_ime_suit_la_composition() {
        let mut ime = ImeState::default();
        assert_eq!(ime.on_event(&preedit("にほ")), ImeOutcome::Redraw);
        assert_eq!(
            ime.view(),
            Some(Preedit {
                text: "にほ",
                caret: Some(6)
            })
        );
        // Le curseur seul bouge : à redessiner.
        let moved = Ime::Preedit("にほ".into(), Some((3, 3)));
        assert_eq!(ime.on_event(&moved), ImeOutcome::Redraw);
        assert_eq!(ime.view().and_then(|p| p.caret), Some(3));
    }

    #[test]
    fn composer_dans_l_historique_ramene_la_vue_en_bas() {
        let mut ime = ImeState::default();
        assert!(!ime.reveals_cursor(5), "sans composition");
        ime.on_event(&preedit("か"));
        assert!(ime.reveals_cursor(5));
        assert!(!ime.reveals_cursor(0), "déjà en bas");
    }
}
