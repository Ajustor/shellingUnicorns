//! Ce que la fenêtre dit d'une mise à jour : la pastille de la barre de
//! titre, son info-bulle et son clic. Repris de dictatingUnicorns.

use domain::update::{restart_needs_confirmation, Version};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateNews {
    /// Les mises à jour sont seulement annoncées : à prendre sur le site.
    Available(Version),
    /// L'exécutable a été remplacé.
    NextLaunch(Version),
    /// L'installeur se lance à la fermeture.
    OnQuit(Version),
}

/// Ce que fait un clic sur la pastille.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeAction {
    OpenSite,
    Restart,
}

/// « Redémarrer maintenant » : tout de suite, ou après confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartFlow {
    Now,
    Ask,
}

impl UpdateNews {
    pub fn version(&self) -> Version {
        match self {
            Self::Available(v) | Self::NextLaunch(v) | Self::OnQuit(v) => *v,
        }
    }

    /// Le texte de la pastille.
    pub fn label(&self) -> String {
        match self {
            Self::Available(v) => format!("v{v} disponible"),
            Self::NextLaunch(v) | Self::OnQuit(v) => format!("v{v} prête"),
        }
    }

    /// L'info-bulle (et le journal).
    pub fn text(&self) -> String {
        match self {
            Self::Available(v) => {
                format!("La version {v} est sortie : cliquer pour ouvrir le site.")
            }
            Self::NextLaunch(v) => format!(
                "Version {v} installée : elle sera là au prochain lancement. \
                 Cliquer pour redémarrer maintenant."
            ),
            Self::OnQuit(v) => format!(
                "Version {v} prête : elle s'installera à la fermeture. \
                 Cliquer pour l'installer et redémarrer maintenant."
            ),
        }
    }

    pub fn action(&self) -> BadgeAction {
        match self {
            Self::Available(_) => BadgeAction::OpenSite,
            Self::NextLaunch(_) | Self::OnQuit(_) => BadgeAction::Restart,
        }
    }

    /// Le texte du dialogue de confirmation.
    pub fn restart_message(&self) -> String {
        let mut text = format!(
            "La version {} est prête. Redémarrer arrête les programmes en cours dans ce terminal.",
            self.version()
        );
        if matches!(self, Self::OnQuit(_)) {
            text.push_str(
                " L'installation attendra que toutes les fenêtres de shellingUnicorns soient fermées.",
            );
        }
        text
    }
}

/// `live` : les processus en cours dans la fenêtre (1 si le shell tourne
/// ou s'ouvre). Le terminal ne tue rien sans le demander.
pub fn restart_flow(live: usize) -> RestartFlow {
    if restart_needs_confirmation(live) {
        RestartFlow::Ask
    } else {
        RestartFlow::Now
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const V: Version = Version {
        major: 0,
        minor: 1,
        patch: 1,
    };

    #[rstest]
    #[case(UpdateNews::Available(V), "v0.1.1 disponible")]
    #[case(UpdateNews::NextLaunch(V), "v0.1.1 prête")]
    #[case(UpdateNews::OnQuit(V), "v0.1.1 prête")]
    fn l_etiquette_de_la_pastille(#[case] news: UpdateNews, #[case] expected: &str) {
        assert_eq!(news.label(), expected);
    }

    #[rstest]
    #[case(
        UpdateNews::Available(V),
        "La version 0.1.1 est sortie : cliquer pour ouvrir le site."
    )]
    #[case(
        UpdateNews::NextLaunch(V),
        "Version 0.1.1 installée : elle sera là au prochain lancement. Cliquer pour redémarrer maintenant."
    )]
    #[case(
        UpdateNews::OnQuit(V),
        "Version 0.1.1 prête : elle s'installera à la fermeture. Cliquer pour l'installer et redémarrer maintenant."
    )]
    fn chaque_nouvelle_dit_ce_qui_l_attend(#[case] news: UpdateNews, #[case] expected: &str) {
        assert_eq!(news.text(), expected);
    }

    #[rstest]
    #[case(UpdateNews::Available(V), BadgeAction::OpenSite)]
    #[case(UpdateNews::NextLaunch(V), BadgeAction::Restart)]
    #[case(UpdateNews::OnQuit(V), BadgeAction::Restart)]
    fn le_clic_de_la_pastille(#[case] news: UpdateNews, #[case] expected: BadgeAction) {
        assert_eq!(news.action(), expected);
    }

    #[rstest]
    #[case(0, RestartFlow::Now)]
    #[case(1, RestartFlow::Ask)]
    fn redemarrer_avec_un_shell_en_cours_demande(
        #[case] live: usize,
        #[case] expected: RestartFlow,
    ) {
        assert_eq!(restart_flow(live), expected);
    }

    #[test]
    fn le_dialogue_du_msi_previent_des_autres_fenetres() {
        assert_eq!(
            UpdateNews::NextLaunch(V).restart_message(),
            "La version 0.1.1 est prête. Redémarrer arrête les programmes en cours dans ce terminal."
        );
        assert!(UpdateNews::OnQuit(V)
            .restart_message()
            .ends_with("toutes les fenêtres de shellingUnicorns soient fermées."));
    }
}
