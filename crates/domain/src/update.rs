//! Les règles des mises à jour : versions, politique, fréquence, redémarrage.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// Ce que l'app fait d'une nouvelle version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdatePolicy {
    /// Télécharger et installer ; effet au prochain lancement.
    #[default]
    Automatic,
    /// Prévenir seulement.
    NotifyOnly,
    /// Ne jamais vérifier (poste géré par un service informatique).
    Off,
}

/// Une valeur de `updates` qui n'existe pas.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas permis (automatic, notify, off)")]
pub struct BadUpdatePolicy(pub String);

impl FromStr for UpdatePolicy {
    type Err = BadUpdatePolicy;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_ascii_lowercase().as_str() {
            "automatic" => Ok(Self::Automatic),
            "notify" => Ok(Self::NotifyOnly),
            "off" => Ok(Self::Off),
            _ => Err(BadUpdatePolicy(text.trim().to_string())),
        }
    }
}

/// Un numéro de version `majeur.mineur.correctif`, avec un `v` facultatif.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

/// Un texte qui n'est pas un numéro de version.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas un numéro de version")]
pub struct BadVersion(pub String);

impl FromStr for Version {
    type Err = BadVersion;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || BadVersion(text.to_string());
        let trimmed = text.trim();
        let digits = trimmed.strip_prefix('v').unwrap_or(trimmed);
        let mut parts = digits.split('.').map(|part| {
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                part.parse::<u64>().map_err(|_| bad())
            } else {
                Err(bad())
            }
        });
        let mut next = || parts.next().ok_or_else(bad)?;
        let version = Self {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        match parts.next() {
            None => Ok(version),
            Some(_) => Err(bad()),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Une vérification par jour.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Faut-il vérifier maintenant (`now`, en secondes depuis l'époque Unix),
/// sachant la dernière vérification ? Une horloge qui recule compte comme
/// une vérification due.
pub fn should_check(last: Option<u64>, now: u64) -> bool {
    match last {
        None => true,
        Some(last) => last > now || now - last > CHECK_INTERVAL_SECS,
    }
}

/// Redémarrer pour appliquer une mise à jour tuerait les `live` processus
/// en cours : il faut alors le confirmer. Le terminal ne redémarre jamais seul.
pub fn restart_needs_confirmation(live: usize) -> bool {
    live > 0
}

/// Le temps qu'un lancement a pour présenter sa première image avant
/// qu'un autre lancement de la même version le croie planté.
pub const STARTUP_GRACE_SECS: u64 = 20;

/// Où en est une version installée par remplacement de l'exécutable
/// (une ligne du fichier `<exe>.update-state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trial {
    /// Installée, pas encore lancée.
    Pending(Version),
    /// Lancée à cette heure (secondes Unix), première image pas encore présentée.
    Started(Version, u64),
    /// A planté avant sa première image : l'ancienne version a été remise.
    RolledBack(Version),
}

/// Une ligne d'état illisible (on l'oublie, en le journalisant).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("état de mise à jour illisible : « {0} »")]
pub struct BadTrial(pub String);

impl FromStr for Trial {
    type Err = BadTrial;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || BadTrial(text.to_string());
        let mut words = text.split_whitespace();
        let keyword = words.next().ok_or_else(bad)?;
        let version: Version = words.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        let trial = match keyword {
            "pending" => Self::Pending(version),
            "rolled-back" => Self::RolledBack(version),
            "started" => {
                let at = words.next().ok_or_else(bad)?;
                if at.is_empty() || !at.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(bad());
                }
                Self::Started(version, at.parse().map_err(|_| bad())?)
            }
            _ => return Err(bad()),
        };
        match words.next() {
            None => Ok(trial),
            Some(_) => Err(bad()),
        }
    }
}

impl fmt::Display for Trial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pending(v) => write!(f, "pending {v}"),
            Self::Started(v, at) => write!(f, "started {v} {at}"),
            Self::RolledBack(v) => write!(f, "rolled-back {v}"),
        }
    }
}

/// Ce que le lancement doit faire de l'état, avant d'ouvrir la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchStep {
    Nothing,
    /// Écrire `Started(v, maintenant)`.
    MarkStarted(Version),
    /// Remettre `.old`, écrire `RolledBack(v)`, relancer.
    RollBack(Version),
    /// L'état ne concerne plus aucune version à venir : l'effacer.
    Forget,
}

/// Ce que fait un lancement de `current` qui trouve `trial`, sachant si
/// `<exe>.old` existe, si le processus de l'essai vit encore (`alive` : il
/// tient le verrou `<exe>.update-trial`), à l'heure `now` (secondes Unix).
/// Un essai vivant, ou lancé à moins de [`STARTUP_GRACE_SECS`] (avant ou
/// après `now` : deux horloges), n'a pas planté ; sinon, c'est un plantage.
pub fn on_launch(
    trial: Option<Trial>,
    current: Version,
    old_exists: bool,
    alive: bool,
    now: u64,
) -> LaunchStep {
    match trial {
        None => LaunchStep::Nothing,
        Some(Trial::Pending(v)) if v == current => LaunchStep::MarkStarted(v),
        Some(Trial::Started(v, at)) if v == current => {
            let starting = alive || now.abs_diff(at) <= STARTUP_GRACE_SECS;
            match (starting, old_exists) {
                (true, _) => LaunchStep::Nothing,
                (false, true) => LaunchStep::RollBack(v),
                (false, false) => LaunchStep::Forget,
            }
        }
        // Une version plus récente attend ou s'essaie (autre fenêtre encore
        // ancienne) : ne pas y toucher.
        Some(Trial::Pending(v) | Trial::Started(v, _)) if current < v => LaunchStep::Nothing,
        Some(Trial::RolledBack(bad)) if current < bad => LaunchStep::Nothing,
        Some(_) => LaunchStep::Forget,
    }
}

/// Le fil peut-il remplacer l'exécutable par `release` ? Non si une autre
/// fenêtre l'a déjà fait pour cette version ou une plus récente.
/// Jamais la version qui a planté (ni une plus ancienne) après un retour.
pub fn may_replace(trial: Option<Trial>, release: Version) -> bool {
    match trial {
        Some(Trial::Pending(v) | Trial::Started(v, _) | Trial::RolledBack(v)) => v < release,
        None => true,
    }
}

/// La première image de `current` valide-t-elle l'essai en cours ?
pub fn first_frame_ends_trial(trial: Option<Trial>, current: Version) -> bool {
    matches!(trial, Some(Trial::Started(v, _)) if v == current)
}

/// La politique appliquée : `automatic` devient `notify` tant que la version
/// lancée est plus ancienne que celle qui a planté (config.toml n'est
/// jamais réécrit).
pub fn effective_policy(
    configured: UpdatePolicy,
    trial: Option<Trial>,
    current: Version,
) -> UpdatePolicy {
    match (configured, trial) {
        (UpdatePolicy::Automatic, Some(Trial::RolledBack(bad))) if current < bad => {
            UpdatePolicy::NotifyOnly
        }
        _ => configured,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn v(major: u64, minor: u64, patch: u64) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    #[rstest]
    #[case("0.1.0", v(0, 1, 0))]
    #[case("v1.12.3", v(1, 12, 3))]
    #[case(" 2.0.10\n", v(2, 0, 10))]
    fn une_version_se_lit(#[case] text: &str, #[case] expected: Version) {
        assert_eq!(text.parse::<Version>(), Ok(expected));
    }

    #[rstest]
    #[case("")]
    #[case("1.2")]
    #[case("1.2.3.4")]
    #[case("1.x.3")]
    #[case("1.2.3-beta")]
    #[case("-1.2.3")]
    #[case("1..3")]
    fn une_mauvaise_version_est_refusee(#[case] text: &str) {
        assert_eq!(text.parse::<Version>(), Err(BadVersion(text.to_string())));
    }

    #[test]
    fn les_versions_se_comparent_par_nombre() {
        assert!(v(0, 10, 0) > v(0, 9, 9));
        assert!(v(1, 0, 0) > v(0, 99, 99));
        assert!(v(0, 1, 1) > v(0, 1, 0));
    }

    #[test]
    fn une_version_s_ecrit() {
        assert_eq!(v(0, 1, 2).to_string(), "0.1.2");
        assert_eq!(
            BadVersion("x".into()).to_string(),
            "« x » n'est pas un numéro de version"
        );
    }

    #[rstest]
    #[case(None, 1_000, true)]
    #[case(Some(1_000), 1_000 + 60, false)]
    #[case(Some(1_000), 1_000 + CHECK_INTERVAL_SECS, false)]
    #[case(Some(1_000), 1_000 + CHECK_INTERVAL_SECS + 1, true)]
    #[case(Some(5_000), 1_000, true)]
    fn on_verifie_une_fois_par_jour(
        #[case] last: Option<u64>,
        #[case] now: u64,
        #[case] expected: bool,
    ) {
        assert_eq!(should_check(last, now), expected);
    }

    #[rstest]
    #[case(0, false)]
    #[case(1, true)]
    #[case(3, true)]
    fn redemarrer_avec_des_processus_demande_confirmation(
        #[case] live: usize,
        #[case] expected: bool,
    ) {
        assert_eq!(restart_needs_confirmation(live), expected);
    }

    #[test]
    fn les_mises_a_jour_sont_automatiques_par_defaut() {
        assert_eq!(UpdatePolicy::default(), UpdatePolicy::Automatic);
    }

    #[rstest]
    #[case("automatic", UpdatePolicy::Automatic)]
    #[case(" Notify ", UpdatePolicy::NotifyOnly)]
    #[case("OFF", UpdatePolicy::Off)]
    fn la_politique_se_lit(#[case] text: &str, #[case] expected: UpdatePolicy) {
        assert_eq!(text.parse::<UpdatePolicy>(), Ok(expected));
    }

    #[test]
    fn une_politique_inconnue_est_refusee_avec_les_valeurs_permises() {
        assert_eq!(
            "jamais".parse::<UpdatePolicy>().map_err(|e| e.to_string()),
            Err("« jamais » n'est pas permis (automatic, notify, off)".to_string())
        );
    }

    const T: u64 = 1_767_000_000;

    #[rstest]
    #[case("pending 0.1.1", Trial::Pending(v(0, 1, 1)))]
    #[case("started 0.1.1 1767000000\n", Trial::Started(v(0, 1, 1), T))]
    #[case(" rolled-back 1.2.3 ", Trial::RolledBack(v(1, 2, 3)))]
    fn l_etat_de_l_essai_se_lit(#[case] text: &str, #[case] expected: Trial) {
        assert_eq!(text.parse::<Trial>(), Ok(expected));
    }

    #[rstest]
    #[case(Trial::Pending(v(0, 1, 1)), "pending 0.1.1")]
    #[case(Trial::Started(v(0, 1, 1), T), "started 0.1.1 1767000000")]
    #[case(Trial::RolledBack(v(0, 1, 1)), "rolled-back 0.1.1")]
    fn l_etat_de_l_essai_s_ecrit(#[case] trial: Trial, #[case] expected: &str) {
        assert_eq!(trial.to_string(), expected);
        assert_eq!(expected.parse::<Trial>(), Ok(trial));
    }

    #[rstest]
    #[case("")]
    #[case("pending")]
    #[case("pending x.y.z")]
    #[case("started 0.1.1")]
    #[case("started 0.1.1 hier")]
    #[case("launched 0.1.1")]
    #[case("pending 0.1.1 de trop")]
    fn un_etat_illisible_est_refuse(#[case] text: &str) {
        assert_eq!(text.parse::<Trial>(), Err(BadTrial(text.to_string())));
    }

    const OLD: bool = true;
    const NO_OLD: bool = false;
    const LATER: u64 = T + STARTUP_GRACE_SECS + 1;

    #[rstest]
    #[case::rien(None, v(0, 1, 1), OLD, LATER, LaunchStep::Nothing)]
    #[case::premier_lancement(
        Some(Trial::Pending(v(0, 1, 1))),
        v(0, 1, 1),
        OLD,
        T,
        LaunchStep::MarkStarted(v(0, 1, 1))
    )]
    #[case::pending_d_une_autre(
        Some(Trial::Pending(v(0, 1, 1))),
        v(0, 1, 0),
        OLD,
        T,
        LaunchStep::Nothing
    )]
    #[case::plantage(
        Some(Trial::Started(v(0, 1, 1), T)),
        v(0, 1, 1),
        OLD,
        LATER,
        LaunchStep::RollBack(v(0, 1, 1))
    )]
    #[case::autre_fenetre_qui_demarre(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), OLD, T + 5, LaunchStep::Nothing)]
    #[case::horloge_qui_recule(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), OLD, T - 100, LaunchStep::RollBack(v(0, 1, 1)))]
    #[case::plantage_sans_old(
        Some(Trial::Started(v(0, 1, 1), T)),
        v(0, 1, 1),
        NO_OLD,
        LATER,
        LaunchStep::Forget
    )]
    #[case::started_d_une_plus_recente(
        Some(Trial::Started(v(0, 1, 2), T)),
        v(0, 1, 1),
        OLD,
        LATER,
        LaunchStep::Nothing
    )]
    #[case::started_d_une_plus_ancienne(
        Some(Trial::Started(v(0, 1, 1), T)),
        v(0, 1, 2),
        OLD,
        LATER,
        LaunchStep::Forget
    )]
    #[case::apres_retour(
        Some(Trial::RolledBack(v(0, 1, 1))),
        v(0, 1, 0),
        NO_OLD,
        LATER,
        LaunchStep::Nothing
    )]
    #[case::reinstallee_a_la_main(
        Some(Trial::RolledBack(v(0, 1, 1))),
        v(0, 1, 1),
        NO_OLD,
        LATER,
        LaunchStep::Forget
    )]
    #[case::plus_recente(
        Some(Trial::RolledBack(v(0, 1, 1))),
        v(0, 1, 2),
        NO_OLD,
        LATER,
        LaunchStep::Forget
    )]
    fn ce_que_fait_un_lancement(
        #[case] trial: Option<Trial>,
        #[case] current: Version,
        #[case] old_exists: bool,
        #[case] now: u64,
        #[case] expected: LaunchStep,
    ) {
        assert_eq!(on_launch(trial, current, old_exists, false, now), expected);
    }

    /// Un essai dont le processus vit encore (il tient `<exe>.update-trial`)
    /// n'a pas planté, même sans image depuis longtemps (lancé réduit, GPU
    /// qui réessaie).
    #[rstest]
    #[case::vivant_longtemps_apres(LATER, LaunchStep::Nothing)]
    #[case::vivant_horloge_qui_recule(T - 100, LaunchStep::Nothing)]
    fn un_essai_vivant_n_est_pas_un_plantage(#[case] now: u64, #[case] expected: LaunchStep) {
        assert_eq!(
            on_launch(
                Some(Trial::Started(v(0, 1, 1), T)),
                v(0, 1, 1),
                OLD,
                true,
                now
            ),
            expected
        );
    }

    /// Une heure de lancement un peu dans le futur (horloges de deux
    /// processus, réglage de l'heure) n'est pas un plantage.
    #[rstest]
    #[case::futur_proche(T - 5, LaunchStep::Nothing)]
    #[case::futur_a_la_limite(T - STARTUP_GRACE_SECS, LaunchStep::Nothing)]
    #[case::futur_lointain(T - STARTUP_GRACE_SECS - 1, LaunchStep::RollBack(v(0, 1, 1)))]
    fn un_lancement_un_peu_dans_le_futur(#[case] now: u64, #[case] expected: LaunchStep) {
        assert_eq!(
            on_launch(
                Some(Trial::Started(v(0, 1, 1), T)),
                v(0, 1, 1),
                OLD,
                false,
                now
            ),
            expected
        );
    }

    #[rstest]
    #[case::rien(None, v(0, 1, 1), true)]
    #[case::deja_installee_par_une_autre_fenetre(
        Some(Trial::Pending(v(0, 1, 1))),
        v(0, 1, 1),
        false
    )]
    #[case::une_plus_recente_attend(Some(Trial::Pending(v(0, 1, 2))), v(0, 1, 1), false)]
    #[case::en_essai(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), false)]
    #[case::une_plus_ancienne_attendait(Some(Trial::Pending(v(0, 1, 1))), v(0, 1, 2), true)]
    #[case::apres_retour(Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 2), true)]
    #[case::pas_la_version_qui_a_plante(Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 1), false)]
    #[case::pas_plus_ancienne_que_celle_qui_a_plante(
        Some(Trial::RolledBack(v(0, 1, 1))),
        v(0, 1, 0),
        false
    )]
    fn remplacer_l_exe_seulement_si_personne_ne_l_a_fait(
        #[case] trial: Option<Trial>,
        #[case] release: Version,
        #[case] expected: bool,
    ) {
        assert_eq!(may_replace(trial, release), expected);
    }

    #[rstest]
    #[case(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), true)]
    #[case(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 0), false)]
    #[case(Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 0), false)]
    #[case(Some(Trial::Pending(v(0, 1, 1))), v(0, 1, 1), false)]
    #[case(None, v(0, 1, 1), false)]
    fn la_premiere_image_valide_l_essai(
        #[case] trial: Option<Trial>,
        #[case] current: Version,
        #[case] expected: bool,
    ) {
        assert_eq!(first_frame_ends_trial(trial, current), expected);
    }

    #[rstest]
    #[case::sans_etat(UpdatePolicy::Automatic, None, v(0, 1, 0), UpdatePolicy::Automatic)]
    #[case::apres_retour(
        UpdatePolicy::Automatic,
        Some(Trial::RolledBack(v(0, 1, 1))),
        v(0, 1, 0),
        UpdatePolicy::NotifyOnly
    )]
    #[case::off_reste_off(
        UpdatePolicy::Off,
        Some(Trial::RolledBack(v(0, 1, 1))),
        v(0, 1, 0),
        UpdatePolicy::Off
    )]
    #[case::notify_reste(
        UpdatePolicy::NotifyOnly,
        Some(Trial::RolledBack(v(0, 1, 1))),
        v(0, 1, 0),
        UpdatePolicy::NotifyOnly
    )]
    #[case::deja_plus_recente(
        UpdatePolicy::Automatic,
        Some(Trial::RolledBack(v(0, 1, 1))),
        v(0, 1, 1),
        UpdatePolicy::Automatic
    )]
    #[case::essai_en_cours(
        UpdatePolicy::Automatic,
        Some(Trial::Started(v(0, 1, 1), T)),
        v(0, 1, 1),
        UpdatePolicy::Automatic
    )]
    fn la_politique_apres_un_retour(
        #[case] configured: UpdatePolicy,
        #[case] trial: Option<Trial>,
        #[case] current: Version,
        #[case] expected: UpdatePolicy,
    ) {
        assert_eq!(effective_policy(configured, trial, current), expected);
    }
}
